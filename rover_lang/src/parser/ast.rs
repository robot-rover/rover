use std::cell::Cell;

use index_vec::IndexVec;
use serde::{Deserialize, Serialize};

use crate::{
    PreVariableRef, VariableRef, error::Span, indices::{CallKey, LocalVarKey, ProgramFnKey}, typing::TypeKey,
};

// Basics

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct TypeSig {
    pub scalar: Ident,
    pub dims: Vec<SrcDim>,
    pub span: Span,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct SrcDim {
    pub kind: SrcDimKind,
    pub span: Span,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum SrcDimKind {
    Sized(i64),
    Generic(Ident),
    Elided,
}

#[derive(Hash, PartialEq, Eq, Debug, Serialize, Deserialize, Clone)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

// TODO: Maybe add borrow() function and return IdentRef { &str, &span }

impl AsRef<str> for Ident {
    fn as_ref(&self) -> &str {
        self.name.as_str()
    }
}

// Expressions
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Expression {
    pub body: ExpressionBody,
    pub span: Span,
    #[serde(skip)]
    pub typ: Cell<Option<TypeKey>>,
}

impl Expression {
    pub fn new(body: ExpressionBody, span: Span) -> Self {
        Expression {
            body,
            span,
            typ: None.into(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IdentRef {
    pub ident: Ident,
    #[serde(skip)]
    pub var_key: Cell<Option<PreVariableRef>>,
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
pub struct Index {
    pub kind: IndexKind,
    pub span: Span,
}
#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum IndexKind {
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
    pub fn binop(
        op: &str,
        start: usize,
        lhs: Expression,
        op_start: usize,
        op_end: usize,
        rhs: Expression,
        end: usize,
    ) -> Expression {
        let call = Call {
            func: Ident {
                name: op.to_owned(),
                span: op_start..op_end,
            },
            args: vec![lhs, rhs],
            key: None.into(),
        };
        Expression::new(ExpressionBody::Call(call), start..end)
    }

    pub fn unop(op: &str, start: usize, op_end: usize, val: Expression, end: usize) -> Expression {
        let call = Call {
            func: Ident {
                name: op.to_owned(),
                span: start..op_end,
            },
            args: vec![val],
            key: None.into(),
        };
        Expression::new(ExpressionBody::Call(call), start..end)
    }
}

// Statements

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Statement {
    pub body: StatementBody,
    pub span: Span,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum StatementBody {
    Void(Expr),
    VarDef(VarDef),
    Assign(Assign),
    ForLoop(ForLoop),
    WhileLoop(WhileLoop),
    IfStmt(IfStmt),
    Ret { key_span: Span, val: Expr },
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
    pub key_span: Span,
    pub var: Ident,
    pub typ: Option<TypeSig>,
    pub range: Expr,
    pub body: Vec<Statement>,
    #[serde(skip)]
    pub var_key: Cell<Option<LocalVarKey>>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct WhileLoop {
    pub key_span: Span,
    pub cond: Expr,
    pub body: Vec<Statement>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct IfStmt {
    pub key_span: Span,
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
