use index_vec::IndexVec;
use ordered_float::OrderedFloat;
use serde::{Deserialize, Serialize};

use crate::{
    LocalVarKey, builtins::Builtin, codegen::type_lowering::RtType,
    parser::ast::Ident,
};

pub mod translate;

index_vec::define_index_type! {
    pub struct BlockKey = u32;
}
index_vec::define_index_type! {
    pub struct FunctionKey = u32;
}
index_vec::define_index_type! {
    pub struct InstrKey = u32;
}
index_vec::define_index_type! {
    pub struct TypeKey = u32;
}
index_vec::define_index_type! {
    pub struct ConstantKey = u32;
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Program {
    pub functions: IndexVec<FunctionKey, Function>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Function {
    pub name: String,
    pub is_pure: bool,
    pub args: Vec<(Ident, TypeKey)>,
    pub ret_type: TypeKey,
    pub body: IndexVec<BlockKey, Block>,
    pub locals: IndexVec<LocalVarKey, TypeKey>,
    pub types: IndexVec<TypeKey, RtType>,
    pub constants: IndexVec<ConstantKey, Literal>,
}

impl Function {}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Block {
    pub instructions: IndexVec<InstrKey, Instr>,
    pub terminator: Option<TermInstr>,
}

impl Block {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Instr {
    pub kind: InstrKind,
    pub output: TypeKey,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum InstrKind {
    Constant(ConstantKey),
    Load {
        slot: LocalVarKey,
    },
    Store {
        slot: LocalVarKey,
        val: InstrKey,
    },
    Call {
        func: CallTarget,
        args: Vec<InstrKey>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CallTarget {
    Builtin(Builtin),
    Program(FunctionKey),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum TermInstr {
    Return(InstrKey),
    // Explicit Backedge for control flow
    Loop(BlockKey),
    Jump(BlockKey),
    Branch {
        cond: InstrKey,
        true_block: BlockKey,
        false_block: BlockKey,
    },
    Trap,
    // Unreachable?
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, Serialize, Deserialize)]
pub enum Literal {
    Int(i64),
    Float(OrderedFloat<f64>),
    String(String),
    Boolean(bool),
    Unit,
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::{CStr, c_char, c_int},
        sync::Mutex,
    };

    use crate::{
        check_program,
        codegen::{
            CodegenContext,
            ir::translate::IrBuilder,
            runtime::{Runtime, RuntimeFn},
        },
        lexer,
        parser::grammar,
        test_foreach,
    };

    fn sample_test(file_name: &str, file_contents: &str) {
        let test_name = format!("codegen-ir-{}", file_name.replace("/", "-"));
        let test_desc = format!("codegen ir test for {}", file_name);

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

        insta::assert_yaml_snapshot!(test_name, ir_functions, &test_desc);
    }

    test_foreach!(sample_test, codegen);
}
