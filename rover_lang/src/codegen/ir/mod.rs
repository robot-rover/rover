use index_vec::IndexVec;
use ordered_float::OrderedFloat;
use serde::{Deserialize, Serialize};

use crate::{
    LocalVarKey, ResolvedType, builtins::Builtin, parser::ast::Ident, tst,
    unique_index_vec::UniqueIndexVec,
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
    pub types: UniqueIndexVec<TypeKey, ResolvedType>,
    pub constants: UniqueIndexVec<ConstantKey, Literal>,
}

impl Function {}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Block {
    instructions: IndexVec<InstrKey, Instr>,
    terminator: Option<TermInstr>,
}

impl Block {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Instr {
    kind: InstrKind,
    output: TypeKey,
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
