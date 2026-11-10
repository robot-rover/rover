mod builtins;

use std::assert_matches;
use std::ffi::CString;

use cranelift_codegen::ir::{Block, FuncRef, InstBuilder, MemFlagsData, TrapCode, Value};
use cranelift_frontend::FunctionBuilder;
use cranelift_jit::JITModule;
use cranelift_module::{DataDescription, FuncId, Module};

use hashbrown::HashMap;
use index_vec::IndexVec;
use itertools::Itertools;

use crate::codegen::{
    runtime::{RuntimeCache, RuntimeFn},
    type_lowering::{BOOLEAN, FALSE, INTEGRAL, TRUE},
};
use crate::{
    codegen::{
        ir, translate_fn_signature,
        type_lowering::{RtType, RtVal},
    },
    indices::{BlockKey, FunctionKey, PlaceKey},
};

use super::CodegenContext;

pub struct FunctionTranslator<'a> {
    function: &'a ir::Function,
    vars: IndexVec<PlaceKey, RtVal>,
    pub builder: FunctionBuilder<'a>,
    module: &'a mut JITModule,
    data_description: &'a mut DataDescription,
    function_ids: &'a IndexVec<FunctionKey, FuncId>,
    local_function_ids: HashMap<FuncId, FuncRef>,
    runtime_ids: &'a mut RuntimeCache<FuncId>,
    runtime_local_ids: RuntimeCache<FuncRef>,
    block_ids: IndexVec<BlockKey, Block>,
}

impl<'a> CodegenContext<'a> {
    pub fn compile_fn(&mut self, func_id: FunctionKey) {
        self.module.clear_context(&mut self.ctx);

        let function = &self.program.functions[func_id];

        self.ctx.func.signature = translate_fn_signature(&function, &mut self.module);

        let mut builder = FunctionBuilder::new(&mut self.ctx.func, &mut self.builder_context);
        let entry_block = builder.create_block();
        builder.append_block_params_for_function_params(entry_block);
        builder.switch_to_block(entry_block);
        builder.seal_block(entry_block);

        let pointer_type = self.module.target_config().pointer_type();

        let vars = function
            .places
            .iter()
            .map(|&ty| RtVal::new(&mut builder, &function.types[ty], pointer_type))
            .collect::<IndexVec<_, _>>();

        let arg_vars =
            &vars[PlaceKey::from_raw(1)..(PlaceKey::from_usize(function.args.len()) + 1)];

        // Assign the block parameters to the variables
        let num_args = builder.block_params(entry_block).len();
        for (arg_idx, var) in (0..num_args).zip_eq(arg_vars.iter().flat_map(|v| v.to_vars())) {
            let val = builder.block_params(entry_block)[arg_idx];
            builder.def_var(var, val);
        }
        let block_ids = function
            .body
            .indices()
            .map(|_| builder.create_block())
            .collect();

        let mut trans = FunctionTranslator {
            function,
            vars,
            builder,
            module: &mut self.module,
            data_description: &mut self.data_description,
            block_ids,
            function_ids: &self.function_ids,
            local_function_ids: HashMap::new(),
            runtime_ids: &mut self.runtime_ids,
            runtime_local_ids: RuntimeCache::default(),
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
                let _result = trans.translate_instr(instr);
            }

            trans.translate_term_instr(block.terminator.as_ref().unwrap());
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
    fn translate_instr(&mut self, instr: &ir::Instr) {
        match instr {
            &ir::Instr::Constant(constant, dest) => {
                self.translate_lit(&self.function.constants[constant], dest);
            }
            &ir::Instr::Load { arr, dest } => {
                let RtVal::DynArray(arr) = &self.vars[arr] else {
                    panic!()
                };
                assert!(arr.dims.is_empty());
                let dest_ty = self.function.types[self.function.places[dest]].unwrap_prim();
                let addr = self.builder.use_var(arr.start);

                // TODO: give CL more guarantees here
                let val = self
                    .builder
                    .ins()
                    .load(dest_ty, MemFlagsData::new(), addr, 0);
                self.builder.def_var(self.vars[dest].unwrap_prim(), val);
            }
            &ir::Instr::Store { src, arr } => {
                let RtVal::DynArray(arr) = &self.vars[arr] else {
                    panic!()
                };
                assert!(arr.dims.is_empty());
                let addr = self.builder.use_var(arr.start);
                let val = self.builder.use_var(self.vars[src].unwrap_prim());

                // TODO: give CL more guarantees here
                self.builder.ins().store(MemFlagsData::new(), val, addr, 0);
            }
            ir::Instr::Call { func, args, dest } => match *func {
                ir::CallTarget::Program(func_key) => {
                    self.translate_call_inst(func_key, args, *dest)
                }
                ir::CallTarget::Builtin(builtin) => self.translate_builtin(builtin, args, *dest),
            },
            &ir::Instr::Immediate(imm, dest) => self.translate_imm(imm, dest),
            ir::Instr::Alloc { lengths, dest } => self.allocate_buffer(lengths, *dest),
            &ir::Instr::Index {
                arr,
                dim,
                index,
                dest,
            } => self.index(arr, dim, index, dest),
            &ir::Instr::Move { src, dest } => {
                assert_eq!(self.function.places[src], self.function.places[dest]);
                let src_vars = self.vars[src].to_vars();
                let dest_vars = self.vars[dest].to_vars();
                for (src_var, dest_var) in src_vars.into_iter().zip_eq(dest_vars) {
                    let val = self.builder.use_var(src_var);
                    self.builder.def_var(dest_var, val);
                }
            }
            &ir::Instr::Len { arr, dim, dest } => {
                let RtVal::DynArray(arr) = &self.vars[arr] else {
                    panic!()
                };
                let val = self.builder.use_var(arr.dims[dim].len);
                self.builder.def_var(self.vars[dest].unwrap_prim(), val);
            }
            &ir::Instr::Assert(cond) => {
                let val = self.builder.use_var(self.vars[cond].unwrap_prim());
                self.builder.ins().trapnz(val, TrapCode::unwrap_user(1));
            },
        };
    }

    fn translate_imm(&mut self, imm: ir::Immediate, dest: PlaceKey) {
        let val = match imm {
            ir::Immediate::Int(i) => self.builder.ins().iconst(INTEGRAL, i),
            ir::Immediate::Float(f) => self.builder.ins().f64const(f),
            ir::Immediate::Boolean(b) => self
                .builder
                .ins()
                .iconst(BOOLEAN, if b { TRUE } else { FALSE }),
            ir::Immediate::Unit => {
                assert_matches!(self.vars[dest], RtVal::Unit);
                return;
            }
        };

        self.builder.def_var(self.vars[dest].unwrap_prim(), val);
    }

    fn translate_lit(&mut self, lit: &ir::Literal, dest: PlaceKey) {
        match lit {
            ir::Literal::String(s) => {
                let pointer = self.module.target_config().pointer_type();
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
                let RtVal::DynArray(arr) = &self.vars[dest] else {
                    panic!()
                };
                // Meta is a null pointer since this is not GC'd memory
                let meta = self.builder.ins().iconst(pointer, 0);
                let start = self.builder.ins().symbol_value(pointer, global);
                let stride = self.builder.ins().iconst(pointer, 1);
                let len = self
                    .builder
                    .ins()
                    .iconst(pointer, i64::try_from(s.len()).unwrap());
                arr.define(&mut self.builder, meta, start, vec![[stride, len]]);
            }
        }
    }

    fn translate_call_inst(&mut self, func_key: FunctionKey, args: &[PlaceKey], dest: PlaceKey) {
        let func_id = self.function_ids[func_key];
        let func_ref = *self.local_function_ids.entry(func_id).or_insert_with(|| {
            self.module
                .declare_func_in_func(func_id, &mut self.builder.func)
        });
        let arg_vals = args
            .iter()
            .flat_map(|&key| self.vars[key].to_vars())
            .map(|var| self.builder.use_var(var))
            .collect::<Vec<_>>();
        let inst = self.builder.ins().call(func_ref, &arg_vals);
        let vals: Vec<Value> = self.builder.inst_results(inst).into();
        println!(
            "call return ty: {:?}",
            self.function.types[self.function.places[dest]]
        );
        self.vars[dest].define(&mut self.builder, &dbg!(vals));
    }

    fn translate_term_instr(&mut self, terminator: &ir::TermInstr) {
        match *terminator {
            ir::TermInstr::Return => {
                let result = self
                    .vars
                    .first()
                    .unwrap()
                    .to_vars()
                    .iter()
                    .map(|&var| self.builder.use_var(var))
                    .collect_vec();
                self.builder.ins().return_(&result);
            }
            ir::TermInstr::Jump(block_key) => {
                self.builder.ins().jump(self.block_ids[block_key], []);
            }
            ir::TermInstr::Branch {
                cond,
                true_block,
                false_block,
            } => {
                let var = self.vars[cond].unwrap_prim();
                let cond = self.builder.use_var(var);
                let true_block = self.block_ids[true_block];
                let false_block = self.block_ids[false_block];
                self.builder
                    .ins()
                    .brif(cond, true_block, [], false_block, []);
            }
            ir::TermInstr::Trap => {
                self.builder.ins().trap(TrapCode::unwrap_user(1));
            }
        }
    }

    fn allocate_buffer(&mut self, lengths: &[PlaceKey], dest: PlaceKey) {
        let malloc = self.get_runtime_fn_ref(RuntimeFn::Malloc);
        let pointer = self.module.target_config().pointer_type();

        let lengths = lengths
            .iter()
            .map(|&key| self.builder.use_var(self.vars[key].unwrap_prim()))
            .collect_vec();

        let length = lengths
            .iter()
            .cloned()
            .reduce(|lhs, rhs| self.builder.ins().imul(lhs, rhs))
            .unwrap_or(self.builder.ins().iconst(pointer, 1));
        let pointer_type = self.module.target_config().pointer_type();
        let RtType::DynArray(elem_ty, dims) = &self.function.types[self.function.places[dest]]
        else {
            panic!()
        };
        assert!(*dims == lengths.len());
        let size = self.builder.ins().imul_imm_u(
            length,
            i64::try_from(elem_ty.rt_layout(pointer_type).size).unwrap(),
        );

        // TODO: don't call if size is 0
        let call_inst = self.builder.ins().call(malloc, &[size]);

        let start = self.builder.inst_results(call_inst)[0];
        let stride = self.builder.ins().iconst(pointer, 1);
        let dims = lengths.iter().map(|&len| [stride, len]).collect();

        let RtVal::DynArray(arr) = &self.vars[dest] else {
            panic!()
        };
        arr.define(&mut self.builder, start, start, dims);
    }

    fn index(&mut self, arr: PlaceKey, dim: usize, index: ir::Index, dest: PlaceKey) {
        let RtType::DynArray(src_ty, _) = &self.function.types[self.function.places[arr]] else {
            panic!()
        };
        let RtType::DynArray(dest_ty, _) = &self.function.types[self.function.places[dest]] else {
            panic!()
        };
        assert!(src_ty == dest_ty);

        let RtVal::DynArray(arr) = &self.vars[arr] else {
            panic!()
        };
        let RtVal::DynArray(dest_arr) = &self.vars[dest] else {
            panic!()
        };
        let pointer_type = self.module.target_config().pointer_type();
        match index {
            ir::Index::Select(place_key) => {
                assert!(dim < arr.dims.len());
                match &arr.dims[..] {
                    [] => unreachable!(),
                    [idx] => {
                        let meta = self.builder.use_var(arr.meta);
                        let start = self.builder.use_var(arr.start);
                        let stride = self.builder.use_var(idx.stride);
                        let elem_bytes = dest_ty.unwrap_prim().bytes();
                        let byte_stride = self.builder.ins().imul_imm_u(stride, elem_bytes as i64);
                        let index = self.builder.use_var(self.vars[place_key].unwrap_prim());
                        let offset = self.builder.ins().imul(byte_stride, index);
                        let new_start = self.builder.ins().iadd(start, offset);
                        dest_arr.define(&mut self.builder, meta, new_start, vec![]);
                    }
                    _ => todo!(),
                }
            }
            ir::Index::Slice(None, None) => {}
            ir::Index::Slice(_start, _end) => todo!(),
            ir::Index::Broadcast => {
                assert!(dest_arr.dims.len() == arr.dims.len() + 1);
                let meta = self.builder.use_var(arr.meta);
                let start = self.builder.use_var(arr.start);
                let mut dims = arr
                    .dims
                    .iter()
                    .map(|rd| {
                        let stride = self.builder.use_var(rd.stride);
                        let len = self.builder.use_var(rd.len);
                        [len, stride]
                    })
                    .collect_vec();
                let one = self.builder.ins().iconst(pointer_type, 1);
                let zero = self.builder.ins().iconst(pointer_type, 0);
                dims.insert(dim, [zero, one]);
                dest_arr.define(&mut self.builder, meta, start, dims);
            }
        }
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
        test_simple,
    };

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = file_name.replace("/", "-");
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

    test_simple!(sample_test);
}
