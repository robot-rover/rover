use index_vec::{IndexVec, define_index_type};
use serde::{Deserialize, Serialize};

use crate::{
    LocalVarKey, VariableRef, parser::ast::{AssignType, Ident}, typing::{
        builtins::Builtin, contract::{ChildContractMap, Contract, ContractKey}, functions::ProgramFnKey, types::{Dim, ResolvedType, Scalar},
    },
};

define_index_type! {
    pub struct ChildKey = u32;
}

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

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum ChildKind {
    Builtin(Builtin),
    Contract(ContractKey),
    Program(ChildFnKey),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct ProgramFnCall {
    pub key: ProgramFnKey,
    pub generics: Vec<Scalar>,
    pub dims: Vec<Dim>,
    // TODO: This is wrong?
    pub contracts: Vec<ChildKind>,
}

impl ProgramFnCall {
    pub fn subst_ty_vars(&self, type_args: &[Scalar], dim_args: &[Dim]) -> Self {
        ProgramFnCall {
            key: self.key,
            generics: self
                .generics
                .iter()
                .map(|ty| ty.subst_ty_vars(type_args))
                .collect(),
            dims: self
                .dims
                .iter()
                .map(|dim| dim.subst_ty_vars(dim_args))
                .collect(),
            contracts: Vec::new(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Call {
    pub func: ChildFnKey,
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
    pub children: IndexVec<ChildKey, ChildKind>,
    pub callees: IndexVec<ChildFnKey, ProgramFnCall>,
    pub children_contract_map: ChildContractMap,
}

index_vec::define_index_type! {
    pub struct ChildFnKey = u32;
}

