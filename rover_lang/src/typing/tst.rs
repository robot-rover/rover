use index_vec::IndexVec;
use serde::{Deserialize, Serialize};

use crate::{
    LocalVarKey, VariableRef,
    parser::ast::{AssignType, Ident},
    typing::{
        builtins::Builtin,
        contract::{Contract, ContractKey},
        functions::ProgramFnKey,
        types::{Dim, ResolvedType, Scalar},
    },
};

// Expressions
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Expression {
    pub body: ExpressionBody,
    pub typ: ResolvedType,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum ExpressionBody {
    Literal(Literal),
    Indexed(Indexed),
    Ident(VariableRef),
    Call(Call),
    Range(Expr, Expr),
}

pub type Expr = Box<Expression>;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum Literal {
    Int(i64),
    Float(f64),
    String(String),
    Array(Vec<Expression>),
    Boolean(bool),
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Indexed {
    pub array: Expr,
    pub indicies: Vec<Index>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum Index {
    Single(Expr),
    Sliced(Option<Expr>, Option<Expr>),
    Broadcast,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum FuncKind {
    Builtin(Builtin),
    Contract(ContractKey),
    Program {
        key: ProgramFnKey,
        generics: Vec<Scalar>,
        dims: Vec<Dim>,
    },
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Call {
    // TODO: this should be a key into the function's children array
    pub func: FuncKind,
    pub args: Vec<Expression>,
}

// Statements

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum Statement {
    Void(Expr),
    VarDef(VarDef),
    Assign(Assign),
    ForLoop(ForLoop),
    WhileLoop(WhileLoop),
    IfStmt(IfStmt),
    Ret(Expr),
    // TODO: Remove this?
    Empty,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct VarDef {
    pub is_val: bool,
    pub value: Expr,
    pub slot: LocalVarKey,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Assign {
    pub target: Expr,
    pub typ: AssignType,
    pub value: Expr,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ForLoop {
    pub var: LocalVarKey,
    pub range: Expr,
    pub body: Vec<Statement>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct WhileLoop {
    pub cond: Expr,
    pub body: Vec<Statement>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IfStmt {
    pub cond: Expr,
    pub body: Vec<Statement>,
    pub else_body: Vec<Statement>,
}

// Top Level
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Program {
    pub functions: IndexVec<ProgramFnKey, FuncDef>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FuncDef {
    pub is_pure: bool,
    pub generics: Vec<Ident>,
    pub named_dims: Vec<Ident>,
    pub args: Vec<(Ident, ResolvedType)>,
    pub ret_type: ResolvedType,
    pub body: Vec<Statement>,
    pub contracts: IndexVec<ContractKey, Contract>,
    pub children: Vec<FuncKind>,
}
