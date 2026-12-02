use serde::{Deserialize, Serialize};

use crate::{
    indices::{DimVarKey, GlobalVarKey, LocalVarKey},
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum VariableRef {
    Local(LocalVarKey),
    Global(GlobalVarKey),
    Dim(DimVarKey),
}
