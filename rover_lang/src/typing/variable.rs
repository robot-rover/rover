use serde::{Deserialize, Serialize};

use crate::{
    indices::{GlobalVarKey, LocalVarKey},
    typing::types::Dim,
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum VariableRef {
    Local(LocalVarKey),
    Global(GlobalVarKey),
    Dim(Dim),
}
