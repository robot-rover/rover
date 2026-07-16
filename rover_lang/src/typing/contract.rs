use serde::{Deserialize, Serialize};

use crate::{parser::ast::Ident, typing::functions::FuncType};

index_vec::define_index_type! {
    pub struct ContractKey = u32;
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Contract {
    pub name: String,
    pub ty: FuncType<()>,
}
