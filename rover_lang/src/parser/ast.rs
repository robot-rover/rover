use std::cell::Cell;

use serde::{Deserialize, Serialize};

use crate::typing::TypeKey;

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
pub enum ExpressionBody {
    Literal(Literal),
    Indexed(Indexed),
    Ident(Ident),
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
}

impl Call {
    pub fn binop(op: &str, lhs: Expression, rhs: Expression) -> Self {
        Call {
            func: Ident {
                name: op.to_owned(),
            },
            args: vec![lhs, rhs],
        }
    }

    pub fn unop(op: &str, val: Expression) -> Self {
        Call {
            func: Ident {
                name: op.to_owned(),
            },
            args: vec![val],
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

pub type Stmt = Box<Statement>;

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct VarDef {
    pub is_val: bool,
    pub name: Ident,
    pub typ: Option<TypeSig>,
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
    pub args: Vec<(Ident, TypeSig)>,
    pub ret_type: Option<TypeSig>,
    pub body: Vec<Statement>,
}

pub trait Walk<'ast> {
    type FuncContext<'m>
    where
        'ast: 'm;
    type BlockContext<'m, 'f>
    where
        'ast: 'm,
        'm: 'f;

    fn visit_program<'m>(prog: &'ast Program) -> Self;
    fn visit_function<'m>(mc: &'m mut Self, func: &'ast FuncDef) -> Self::FuncContext<'m> where 'ast: 'm;
    fn init_block<'m, 'f>(
        fc: &'f mut Self::FuncContext<'m>,
        func: &'ast FuncDef,
    ) -> Self::BlockContext<'m, 'f> where 'ast: 'm, 'm: 'f;
    fn sub_block<'m, 'nb, 'f: 'nb>(
        bc: &'nb mut Self::BlockContext<'m, 'f>,
        parent_stmt: &'ast Statement,
    ) -> Self::BlockContext<'m, 'nb>;
    fn visit_stmt<'m, 'f>(bc: &mut Self::BlockContext<'m, 'f>, stmt: &'ast Statement) where 'ast: 'm, 'm: 'f;
    fn visit_expr<'m, 'f>(bc: &mut Self::BlockContext<'m, 'f>, expr: &'ast Expression) where 'ast: 'm, 'm: 'f;
}

pub fn walk_program<'ast, W: Walk<'ast>>(prog: &'ast Program) {
    let mut mc = W::visit_program(prog);

    for func in &prog.functions {
        walk_func::<W>(func, &mut mc);
    }
}

pub fn walk_func<'ast, 'f, W: Walk<'ast>>(func: &'ast FuncDef, mc: &'f mut W) {
    let mut fc = W::visit_function(mc, func);
    let bc = W::init_block(&mut fc, func);
    walk_block::<W>(&func.body, bc);
}

pub fn walk_block<'m, 'f, 'ast, W: Walk<'ast>>(
    block: &'ast Vec<Statement>,
    mut bc: W::BlockContext<'m, 'f>,
) {
    for stmt in block {
        walk_stmt::<W>(stmt, &mut bc);
    }
}

pub fn walk_stmt<'m, 'f, 'ast, W: Walk<'ast>>(
    stmt: &'ast Statement,
    bc: &mut W::BlockContext<'m, 'f>,
) {
    W::visit_stmt(bc, stmt);

    match stmt {
        Statement::Void(expr)
        | Statement::VarDef(VarDef { value: expr, .. })
        | Statement::Ret(expr) => walk_expr::<W>(expr, bc),
        Statement::Assign(Assign { target, value, .. }) => {
            walk_expr::<W>(target, bc);
            walk_expr::<W>(value, bc);
        }
        Statement::ForLoop(ForLoop { body, .. }) | Statement::WhileLoop(WhileLoop { body, .. }) => {
            let new_bc = W::sub_block(bc, stmt);
            walk_block::<W>(body, new_bc);
        }
        Statement::IfStmt(IfStmt {
            body, else_body, ..
        }) => {
            let new_bc = W::sub_block(bc, stmt);
            walk_block::<W>(body, new_bc);
            let new_bc = W::sub_block(bc, stmt);
            walk_block::<W>(else_body, new_bc);
        }
        Statement::Empty => {}
    };
}

pub fn walk_expr<'ast, 'm, 'f, W: Walk<'ast>>(
    expr: &'ast Expression,
    bc: &mut W::BlockContext<'m, 'f>,
) {
    W::visit_expr(bc, expr);
}
