use serde::{Deserialize, Serialize};

use crate::{
    Dim, indices::{DimVarKey, GlobalVarKey, LocalVarKey}, typing::types::DimKey,
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PreVariableRef {
    Local(LocalVarKey),
    Global(GlobalVarKey),
    Dim(DimKey),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum VariableRef {
    Local(LocalVarKey),
    Global(GlobalVarKey),
    Dim(Dim),
}
