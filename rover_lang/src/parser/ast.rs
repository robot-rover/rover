use std::cell::Cell;

use serde::{Deserialize, Serialize};

use crate::{CallKey, LocalVarKey, VariableRef, typing::TypeKey};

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

pub type Stmt = Box<Statement>;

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

pub trait Walk<'ast, 'm>
where
    'ast: 'm,
{
    type Context;
    type BlockContext<'f>
    where
        'm: 'f;

    fn visit_function(ctx: Self::Context, func: &'ast FuncDef) -> Self;
    fn init_block<'f>(fc: &'f mut Self, func: &'ast FuncDef) -> Self::BlockContext<'f>
    where
        'm: 'f;
    fn sub_block<'nb, 'f: 'nb>(
        bc: &'nb mut Self::BlockContext<'f>,
        parent_stmt: &'ast Statement,
    ) -> Self::BlockContext<'nb>
    where
        'm: 'f;
    fn visit_stmt<'f>(bc: &mut Self::BlockContext<'f>, stmt: &'ast Statement)
    where
        'm: 'f;
    fn visit_expr<'f>(bc: &mut Self::BlockContext<'f>, expr: &'ast Expression)
    where
        'm: 'f;
}

pub fn walk_func<'ast, 'm, 'f, W: Walk<'ast, 'm>>(func: &'ast FuncDef, mc: W::Context) -> W {
    let mut fc = W::visit_function(mc, func);
    let bc = W::init_block(&mut fc, func);
    walk_block::<W>(&func.body, bc);

    fc
}

pub fn walk_block<'m, 'f, 'ast, W: Walk<'ast, 'm>>(
    block: &'ast Vec<Statement>,
    mut bc: W::BlockContext<'f>,
) {
    for stmt in block {
        walk_stmt::<W>(stmt, &mut bc);
    }
}

pub fn walk_stmt<'m, 'f, 'ast, W: Walk<'ast, 'm>>(
    stmt: &'ast Statement,
    bc: &mut W::BlockContext<'f>,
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
        Statement::ForLoop(ForLoop { body, range, .. }) => {
            walk_expr::<W>(range, bc);
            let new_bc = W::sub_block(bc, stmt);
            walk_block::<W>(body, new_bc);
        }
        Statement::WhileLoop(WhileLoop { body, cond }) => {
            walk_expr::<W>(cond, bc);
            let new_bc = W::sub_block(bc, stmt);
            walk_block::<W>(body, new_bc);
        }
        Statement::IfStmt(IfStmt {
            body, else_body, cond,
        }) => {
            walk_expr::<W>(cond, bc);
            let new_bc = W::sub_block(bc, stmt);
            walk_block::<W>(body, new_bc);
            let new_bc = W::sub_block(bc, stmt);
            walk_block::<W>(else_body, new_bc);
        }
        Statement::Empty => {}
    };
}

pub fn walk_expr<'ast, 'm, 'f, W: Walk<'ast, 'm>>(
    expr: &'ast Expression,
    bc: &mut W::BlockContext<'f>,
) {
    W::visit_expr(bc, expr);

    match &expr.body {
        ExpressionBody::Literal(literal) => {
            match literal {
                Literal::Array(elements) => {
                    for element in elements {
                        walk_expr::<W>(element, bc);
                    }
                }
                _ => {}
            }
        },
        ExpressionBody::Indexed(indexed) => {
            walk_expr::<W>(&indexed.array, bc);
            for index in &indexed.indicies {
                match index {
                    Index::Single(expr) => walk_expr::<W>(expr, bc),
                    Index::Sliced(start, end) => {
                        if let Some(start_expr) = start {
                            walk_expr::<W>(start_expr, bc);
                        }
                        if let Some(end_expr) = end {
                            walk_expr::<W>(end_expr, bc);
                        }
                    }
                    Index::Broadcast => {}
                }
            }
        },
        ExpressionBody::Ident(_ident_ref) => {},
        ExpressionBody::Call(call) => {
            for arg in &call.args {
                walk_expr::<W>(arg, bc);
            }
        },
        ExpressionBody::Range(start, end) => {
            walk_expr::<W>(start, bc);
            walk_expr::<W>(end, bc);
        }
    }
}
