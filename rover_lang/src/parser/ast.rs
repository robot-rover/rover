use serde::{Serialize, Deserialize};

// Basics

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Type {
    pub scalar: Ident,
    pub dims: Vec<Dim>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum Dim {
    Sized(i64),
    Generic(Ident),
    Elided,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Ident {
    pub name: String,
}

// Expressions

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum Expression {
    Literal(Literal),
    Binary(Binary),
    Indexed(Indexed),
    Ident(Ident),
    Call(Call),
    Range(Expr, Expr),
    Unary(Unary),
}

pub type Expr = Box<Expression>;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum Literal {
    Int(i64),
    Float(f64),
    String(String),
    Array(Vec<Expression>),
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Binary {
    pub lhs: Expr,
    pub rhs: Expr,
    pub op: BinaryOp,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,

    Less,
    Greater,
    Eq,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Unary {
    pub val: Expr,
    pub op: UnaryOp,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub enum UnaryOp {
    Not,
    Neg,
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
    pub args: Vec<Expr>,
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

pub type Stmt = Box<Statement>;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct VarDef {
    pub is_val: bool,
    pub name: Ident,
    pub typ: Option<Type>,
    pub value: Expr,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Assign {
    pub target: Expr,
    pub typ: AssignType,
    pub value: Expr,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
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
    pub name: Ident,
    pub generics: Vec<Ident>,
    pub args: Vec<(Ident, Type)>,
    pub ret_type: Option<Type>,
    pub body: Vec<Statement>,
}
