use serde::{Deserialize, Serialize};

use crate::{
    indices::{DimVarKey, GlobalVarKey, LocalVarKey},
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum VariableRef {
    Local(LocalVarKey),
    Global(GlobalVarKey),
    Dim(DimVarKey),
}
