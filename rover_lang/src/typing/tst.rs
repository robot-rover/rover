
use index_vec::IndexVec;
use serde::{Deserialize, Serialize};

use crate::{
    LocalVarKey, VariableRef,
    parser::ast::{AssignType, Ident},
    typing::{
        contract::{Contract, ContractKey},
        functions::CallKind,
        types::ResolvedType,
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

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Call {
    pub func: CallKind,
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

pub type Stmt = Box<Statement>;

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
    pub functions: Vec<FuncDef>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct FuncDef {
    pub is_pure: bool,
    pub generics: Vec<Ident>,
    pub args: Vec<(Ident, ResolvedType)>,
    pub ret_type: ResolvedType,
    pub body: Vec<Statement>,
    pub contracts: IndexVec<ContractKey, Contract>,
}
