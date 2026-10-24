use index_vec::IndexVec;
use ordered_float::OrderedFloat;
use serde::{Deserialize, Serialize};

use crate::{LocalVarKey, builtins::Builtin, codegen::type_lowering::RtType, parser::ast::Ident};

pub mod translate;

index_vec::define_index_type! {
    pub struct BlockKey = u32;
}
index_vec::define_index_type! {
    pub struct FunctionKey = u32;
}
index_vec::define_index_type! {
    pub struct PlaceKey = u32;
}
index_vec::define_index_type! {
    pub struct TypeKey = u32;
}
index_vec::define_index_type! {
    pub struct ConstantKey = u32;
}
index_vec::define_index_type! {
    pub struct StackSlotKey = u32;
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
    pub places: IndexVec<PlaceKey, TypeKey>,
    pub types: IndexVec<TypeKey, RtType>,
    pub constants: IndexVec<ConstantKey, Literal>,
}

impl Function {}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Block {
    pub instructions: Vec<Instr>,
    pub terminator: Option<TermInstr>,
}

impl Block {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Instr {
    Constant(ConstantKey, PlaceKey),
    Immediate(Immediate, PlaceKey),
    Load {
        mem: Memory,
        dest: PlaceKey,
    },
    Move {
        src: PlaceKey,
        dest: PlaceKey,
    },
    Store {
        src: PlaceKey,
        mem: Memory,
    },
    Call {
        func: CallTarget,
        args: Vec<PlaceKey>,
        dest: PlaceKey,
    },
    Alloc {
        lengths: Vec<PlaceKey>,
        dest: PlaceKey,
    },
    Index {
        ptr: PlaceKey,
        dim: usize,
        index: Index,
        dest: PlaceKey,
    },
    Len {
        ptr: PlaceKey,
        dim: usize,
        dest: PlaceKey,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Memory {
    pub ptr: PlaceKey,
}

impl Memory {
    fn at(ptr: PlaceKey) -> Self {
        Memory { ptr }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CallTarget {
    Builtin(Builtin),
    Program(FunctionKey),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum TermInstr {
    Return,
    // Explicit Backedge for control flow
    Jump(BlockKey),
    Branch {
        cond: PlaceKey,
        true_block: BlockKey,
        false_block: BlockKey,
    },
    Trap,
    // Unreachable?
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, Serialize, Deserialize)]
pub enum Literal {
    String(String),
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize)]
pub enum Immediate {
    Int(i64),
    Float(f64),
    Boolean(bool),
    Unit,
}

#[derive(Copy, Clone, Debug, Serialize, Deserialize)]
pub enum Index {
    Select(PlaceKey),
    Slice(Option<PlaceKey>, Option<PlaceKey>),
    Broadcast { insert: bool },
}

#[cfg(test)]
mod tests {

    use crate::{
        check_program, codegen::ir::translate::IrBuilder, lexer, parser::grammar, test_foreach,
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

    test_foreach!(sample_test);
}
