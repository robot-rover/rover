use std::cell::Cell;

use index_vec::IndexVec;
use serde::{Deserialize, Serialize};

use crate::{
    VariableRef,
    indices::{CallKey, LocalVarKey, ProgramFnKey},
    typing::TypeKey,
};

// Basics

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TypeSig {
    pub scalar: Ident,
    pub dims: Vec<SrcDim>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum SrcDim {
    Sized(i64),
    Generic(Ident),
    Elided,
}

#[derive(Hash, PartialEq, Eq, Debug, Serialize, Deserialize, Clone)]
pub struct Ident {
    pub name: String,
}

// Expressions
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Expression {
    pub body: ExpressionBody,
    #[serde(skip)]
    pub typ: Cell<Option<TypeKey>>,
}

impl Expression {
    pub fn new(body: ExpressionBody) -> Self {
        Expression {
            body,
            typ: None.into(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IdentRef {
    pub ident: Ident,
    #[serde(skip)]
    pub var_key: Cell<Option<VariableRef>>,
}

impl IdentRef {
    pub fn new(ident: Ident) -> Self {
        IdentRef {
            ident,
            var_key: None.into(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum ExpressionBody {
    Literal(Literal),
    Indexed(Indexed),
    Ident(IdentRef),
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
    pub func: Ident,
    pub args: Vec<Expression>,
    pub key: Cell<Option<CallKey>>,
}

impl Call {
    pub fn binop(op: &str, lhs: Expression, rhs: Expression) -> Self {
        Call {
            func: Ident {
                name: op.to_owned(),
            },
            args: vec![lhs, rhs],
            key: None.into(),
        }
    }

    pub fn unop(op: &str, val: Expression) -> Self {
        Call {
            func: Ident {
                name: op.to_owned(),
            },
            args: vec![val],
            key: None.into(),
        }
    }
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
    Empty,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct VarDef {
    pub is_val: bool,
    pub name: Ident,
    pub typ: Option<TypeSig>,
    pub value: Expr,
    #[serde(skip)]
    pub var_key: Cell<Option<LocalVarKey>>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Assign {
    pub target: Expr,
    pub typ: AssignType,
    pub value: Expr,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy)]
pub enum AssignType {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct ForLoop {
    pub var: Ident,
    pub range: Expr,
    pub body: Vec<Statement>,
    #[serde(skip)]
    pub var_key: Cell<Option<LocalVarKey>>,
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
    pub name: Ident,
    pub generics: Vec<Ident>,
    pub args: Vec<(Ident, TypeSig)>,
    pub ret_type: Option<TypeSig>,
    pub body: Vec<Statement>,
}
