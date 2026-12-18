use index_vec::IndexVec;
use serde::{Deserialize, Serialize};

use crate::{
    TypingError, VariableRef,
    error::Span,
    indices::{ChildFnKey, ContractKey, DimVarKey, LocalVarKey, ProgramFnKey},
    parser::ast::{AssignType, Ident},
    typing::{
        builtins::Builtin,
        contract::{ChildContractMap, Contract},
        types::{Dim, ResolvedType, Scalar},
    },
};

// TODO: add spans to all y'all

// Expressions
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Expression {
    pub body: ExpressionBody,
    pub typ: ResolvedType,
    pub span: Span,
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
    Unit,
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

#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum Child {
    Builtin(Builtin, usize),
    Contract(ContractKey),
    Program(ChildFnKey, usize),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct ProgramFnCall {
    pub key: ProgramFnKey,
    pub generics: Vec<Scalar>,
    // pub dims: IndexVec<DimVarKey, Dim>,
}

impl ProgramFnCall {
    pub fn subst_ty_vars(
        &self,
        type_args: &[Scalar], /* dim_args: &IndexSlice<DimVarKey, [Dim]> */
    ) -> Self {
        ProgramFnCall {
            key: self.key,
            generics: self
                .generics
                .iter()
                .map(|ty| ty.subst_ty_vars(type_args))
                .collect(),
            // dims: self
            //     .dims
            //     .iter()
            //     .map(|dim| dim.subst_ty_vars(dim_args))
            //     .collect(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Call {
    pub func: Option<Child>,
    pub args: Vec<Expression>,
    pub dims: IndexVec<DimVarKey, Dim>,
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
    Ret { key_span: Span, val: Expr },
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
    pub key_span: Span,
    pub var: LocalVarKey,
    pub range: Expr,
    pub body: Vec<Statement>,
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
    pub name: String,
    pub is_pure: bool,
    pub generics: Vec<Ident>,
    pub named_dims: IndexVec<DimVarKey, Option<Ident>>,
    pub args: Vec<(Ident, ResolvedType)>,
    pub ret_type: ResolvedType,
    pub body: Vec<Statement>,
    // TODO: This should be a unique index vec
    pub contracts: IndexVec<ContractKey, Contract>,
    pub callees: IndexVec<ChildFnKey, (ProgramFnCall, Span)>,
    pub children_contract_map: ChildContractMap,
    pub locals: IndexVec<LocalVarKey, ResolvedType>,
    pub errors: Vec<TypingError>,
}

impl FuncDef {
    fn arg(&self, arg_idx: usize) -> LocalVarKey {
        assert!(arg_idx < self.args.len());
        LocalVarKey::new(arg_idx)
    }

    fn dim(&self, dim_idx: DimVarKey) -> LocalVarKey {
        assert!(dim_idx < self.named_dims.len());
        LocalVarKey::new(self.args.len() + dim_idx.index())
    }
}
