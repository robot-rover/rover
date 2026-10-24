mod builtins;

use std::ffi::CString;

use cranelift_codegen::ir::{Block, FuncRef, InstBuilder, MemFlagsData, TrapCode, Value};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_jit::JITModule;
use cranelift_module::{DataDescription, FuncId, Module};

use hashbrown::HashMap;
use index_vec::IndexVec;
use itertools::Itertools;

use crate::codegen::{
    runtime::{RuntimeCache, RuntimeFn}, type_lowering::{BOOLEAN, INTEGRAL, RtArray, RtDim},
};
use crate::{
    LocalVarKey,
    codegen::{
        ir, translate_fn_signature,
        type_lowering::{RtType, RtVal},
    },
};

use super::CodegenContext;

pub struct FunctionTranslator<'a> {
    function: &'a ir::Function,
    local_vars: IndexVec<LocalVarKey, Vec<Variable>>,
    builder: FunctionBuilder<'a>,
    module: &'a mut JITModule,
    data_description: &'a mut DataDescription,
    function_ids: &'a IndexVec<ir::FunctionKey, FuncId>,
    local_function_ids: HashMap<FuncId, FuncRef>,
    runtime_ids: &'a mut RuntimeCache<FuncId>,
    runtime_local_ids: RuntimeCache<FuncRef>,
    block_ids: IndexVec<ir::BlockKey, Block>,
    instr_results: IndexVec<ir::InstrKey, RtVal>,
    return_slot: Option<Value>,
}

impl<'a> CodegenContext<'a> {
    pub fn compile_fn(&mut self, func_id: ir::FunctionKey) {
        self.module.clear_context(&mut self.ctx);

        let function = &self.program.functions[func_id];

        self.ctx.func.signature = translate_fn_signature(&function, &mut self.module);

        let mut builder = FunctionBuilder::new(&mut self.ctx.func, &mut self.builder_context);
        let entry_block = builder.create_block();
        builder.append_block_params_for_function_params(entry_block);
        builder.switch_to_block(entry_block);
        builder.seal_block(entry_block);

        let pointer_type = self.module.target_config().pointer_type();

        let local_vars = function
            .locals
            .iter()
            .map(|&ty| {
                function.types[ty]
                    .to_cl_type(pointer_type)
                    .into_iter()
                    .map(|ty| builder.declare_var(ty))
                    .collect::<Vec<_>>()
            })
            .collect::<IndexVec<_, _>>();

        // Assign the block parameters to the variables
        let num_args = builder.block_params(entry_block).len();
        for (arg_idx, &var) in (0..num_args).zip(local_vars.iter().flat_map(|v| v.iter())) {
            let val = builder.block_params(entry_block)[arg_idx];
            builder.def_var(var, val);
        }
        let return_slot = if function.types[function.ret_type].needs_slot() {
            Some(*builder.block_params(entry_block).last().unwrap())
        } else {
            None
        };

        let block_ids = function
            .body
            .indices()
            .map(|_| builder.create_block())
            .collect();

        let mut trans = FunctionTranslator {
            function,
            local_vars,
            builder,
            module: &mut self.module,
            data_description: &mut self.data_description,
            block_ids,
            function_ids: &self.function_ids,
            local_function_ids: HashMap::new(),
            runtime_ids: &mut self.runtime_ids,
            runtime_local_ids: RuntimeCache::default(),
            instr_results: IndexVec::new(),
            return_slot,
        };

        trans
            .builder
            .ins()
            .jump(*trans.block_ids.first().unwrap(), []);

        // TODO: translate blocks
        for (block_key, block) in trans.function.body.iter_enumerated() {
            println!("translating block {:?}", block);
            trans.builder.switch_to_block(trans.block_ids[block_key]);

            for instr in &block.instructions {
                println!("translating instr {:?}", instr);
                let result = trans.translate_instr(instr);
                trans.instr_results.push(result);
            }

            trans.translate_term_instr(block.terminator.as_ref().unwrap());
            trans.instr_results.clear();
        }
        trans.builder.seal_all_blocks();

        let frontend_config = trans.module.target_config();
        trans.builder.finalize(frontend_config);

        self.module
            .define_function(self.function_ids[func_id], &mut self.ctx)
            .unwrap();
    }
}

impl<'a> FunctionTranslator<'a> {
    fn translate_instr(&mut self, instr: &ir::Instr) -> RtVal {
        let output = &self.function.types[instr.output];
        let result = match &instr.kind {
            &ir::InstrKind::Constant(constant_key) => {
                self.translate_lit(&self.function.constants[constant_key])
            }
            &ir::InstrKind::Load { slot } => {
                let vals = self.local_vars[slot]
                    .iter()
                    .map(|&v| self.builder.use_var(v))
                    .collect::<Vec<_>>();
                RtVal::new(&vals, output)
            }
            &ir::InstrKind::Store { slot, val } => {
                let rt_vals = self.instr_results[val].to_vals();
                let vars = &self.local_vars[slot];
                for (var, val) in vars.iter().cloned().zip(rt_vals) {
                    self.builder.def_var(var, val);
                }
                RtVal::Unit
            }
            ir::InstrKind::Call { func, args } => match *func {
                ir::CallTarget::Program(func_key) => {
                    self.translate_call_inst(func_key, args, output)
                }
                ir::CallTarget::Builtin(builtin) => self.translate_builtin(builtin, args, output),
            },
            ir::InstrKind::PtrLoad { mem } => {
                let pointer_type = self.module.target_config().pointer_type();
                let [cl_ty] = *output.to_cl_type(pointer_type) else { panic!() };
                // TODO: give CL more guarantees here
                let [addr] = *self.instr_results[mem.ptr].to_vals() else { panic!() };

                let val = self.builder.ins().load(cl_ty, MemFlagsData::new(), addr, 0);
                RtVal::new(&[val], output)
            },
            ir::InstrKind::PtrStore { val, mem } => {
                let pointer_type = self.module.target_config().pointer_type();
                let [cl_ty] = *output.to_cl_type(pointer_type) else { panic!() };
                // TODO: give CL more guarantees here
                let [addr] = *self.instr_results[mem.ptr].to_vals() else { panic!() };
                let [val] = *self.instr_results[*val].to_vals() else { panic!() };

                // TODO: give CL more guarantees here
                self.builder.ins().store(MemFlagsData::new(), val, addr, 0);
                RtVal::Unit
            },
            ir::InstrKind::GetReturnSlot => {
                RtVal::new(&[self.return_slot.unwrap()], output)
            },
            ir::InstrKind::Immediate(imm) => self.translate_imm(imm),
            ir::InstrKind::Alloc { lengths } => RtVal::DynArray(self.allocate_buffer(lengths, output)),
            &ir::InstrKind::Index { ptr, dim, index } => self.index(ptr, dim, index, output),
        };

        assert!(
            output.value_valid(&result),
            "value {:?} from {:?} is not valid for type {:?}",
            result,
            instr,
            output
        );

        result
    }

    fn translate_imm(&mut self, imm: &ir::Immediate) -> RtVal {
        match imm {
            &ir::Immediate::Int(i) => RtVal::Primitive(self.builder.ins().iconst(INTEGRAL, i)),
            &ir::Immediate::Float(f) => RtVal::Primitive(self.builder.ins().f64const(f)),
            &ir::Immediate::Boolean(b) => {
                RtVal::Primitive(self.builder.ins().iconst(BOOLEAN, if b { 1 } else { 0 }))
            }
            ir::Immediate::Unit => RtVal::Unit,
        }
    }

    fn translate_lit(&mut self, lit: &ir::Literal) -> RtVal {
        match lit {
            ir::Literal::String(s) => {
                let pointer = self.module.target_config().pointer_type();

                let stride = self.builder.ins().iconst(pointer, 1);
                let len = self.builder.ins().iconst(pointer, i64::try_from(s.len()).unwrap(),
                );
                let data_id = self.module.declare_anonymous_data(false, false).unwrap();
                self.data_description.define(
                    CString::new(s.as_str())
                        .unwrap()
                        .into_bytes_with_nul()
                        .into_boxed_slice(),
                );
                self.module
                    .define_data(data_id, &self.data_description)
                    .unwrap();
                self.data_description.clear();
                let global = self
                    .module
                    .declare_data_in_func(data_id, &mut self.builder.func);
                RtVal::DynArray(RtArray {
                    base: self.builder.ins().symbol_value(pointer, global),
                    offset: self.builder.ins().iconst(pointer, 0),
                    dims: vec![RtDim { stride, len }],
                })
            }
        }
    }

    fn translate_call_inst(
        &mut self,
        func_key: ir::FunctionKey,
        args: &[ir::InstrKey],
        ty: &RtType,
    ) -> RtVal {
        let func_id = self.function_ids[func_key];
        let func_ref = *self.local_function_ids.entry(func_id).or_insert_with(|| {
            self.module
                .declare_func_in_func(func_id, &mut self.builder.func)
        });
        let arg_vals = args
            .iter()
            .flat_map(|&key| self.instr_results[key].to_vals())
            .collect::<Vec<_>>();
        let inst = self.builder.ins().call(func_ref, &arg_vals);
        let vals = self.builder.inst_results(inst);
        RtVal::new(vals, ty)
    }

    fn translate_term_instr(&mut self, terminator: &ir::TermInstr) {
        match *terminator {
            ir::TermInstr::Return(Some(instr_key)) => {
                let result = self.instr_results[instr_key].to_vals();
                self.builder.ins().return_(&result);
            }
            ir::TermInstr::Return(None) => {
                self.builder.ins().return_(&[]);
            }
            ir::TermInstr::Loop(block_key) | ir::TermInstr::Jump(block_key) => {
                self.builder.ins().jump(self.block_ids[block_key], []);
            }
            ir::TermInstr::Branch {
                cond,
                true_block,
                false_block,
            } => {
                let &RtVal::Primitive(cond_val) = &self.instr_results[cond] else { panic!() };
                let true_block = self.block_ids[true_block];
                let false_block = self.block_ids[false_block];
                self.builder
                    .ins()
                    .brif(cond_val, true_block, [], false_block, []);
            }
            ir::TermInstr::Trap => {
                self.builder.ins().trap(TrapCode::unwrap_user(1));
            }
        }
    }

    fn allocate_buffer(&mut self, lengths: &[ir::InstrKey], output: &RtType) -> RtArray {
        assert_eq!(lengths.len(), 0);

        let malloc = self.get_runtime_fn_ref(RuntimeFn::Malloc);

        let lengths = lengths.iter().map(|&key| self.instr_results[key].unwrap_prim()).collect_vec();

        let length = lengths.iter().cloned().reduce(|lhs, rhs| self.builder.ins().imul(lhs, rhs)).unwrap();
        let pointer_type = self.module.target_config().pointer_type();
        let size = self.builder.ins().imul_imm_u(length, i64::try_from(output.rt_layout(pointer_type).size).unwrap());

        // TODO: don't call if size is 0
        let call_inst = self.builder.ins().call(malloc, &[size]);

        let pointer = self.module.target_config().pointer_type();
        let base = self.builder.inst_results(call_inst)[0];
        let offset = self.builder.ins().iconst(pointer, 0);
        let stride = self.builder.ins().iconst(pointer, 1);
        let dims = lengths.iter().map(|&len| RtDim { len, stride }).collect();

        RtArray { base, offset, dims }
    }

    fn index(&self, ptr: ir::InstrKey, dim: usize, index: ir::Index, output: &RtType) -> RtVal {
        todo!()
    }
}

#[cfg(test)]
mod tests {

    use cranelift_codegen::write_function;

    use crate::{
        check_program,
        codegen::{CodegenContext, ir::translate::IrBuilder, runtime::Runtime},
        lexer,
        parser::grammar,
        test_foreach,
    };

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("codegen-cl-{}", file_name.replace("/", "-"));
        let test_desc = format!("codegen cranelift test for {}", file_name);

        let lexer = lexer::Lexer::new(file_contents);

        let tree = grammar::ProgramParser::new().parse(lexer).unwrap();
        let typed_tree = check_program(&tree);

        let tst_main_key = typed_tree
            .functions
            .iter_enumerated()
            .filter(|(_k, f)| &f.name == "main")
            .next()
            .unwrap()
            .0;

        let mut builder = IrBuilder::new(&typed_tree);
        let _ir_main_key = builder.translate(tst_main_key);
        let ir_functions = builder.finish();

        let runtime = Runtime::new();
        let mut context = CodegenContext::new(runtime, &ir_functions);
        let mut clif_functions = Vec::<String>::new();
        for func in ir_functions.functions.indices() {
            context.compile_fn(func);
            let mut clif = String::new();
            write_function(&mut clif, &context.ctx.func).unwrap();
            clif_functions.push(ir_functions.functions[func].name.clone());
            clif_functions.push(clif);
        }

        let result = clif_functions.join("\n");

        insta::assert_snapshot!(test_name, result, &test_desc);
    }

    test_foreach!(sample_test);
}
