index_vec::define_index_type! {
    pub struct LocalVarKey = u32;
}
index_vec::define_index_type! {
    pub struct GlobalVarKey = u32;
}

#[derive(Debug, Clone, Copy)]
pub enum VariableRef {
    Local(LocalVarKey),
    Global(GlobalVarKey),
}
