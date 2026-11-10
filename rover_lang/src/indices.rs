#![allow(deprecated)]

// From typing/variable.rs
index_vec::define_index_type! {
    pub struct LocalVarKey = u32;
}
index_vec::define_index_type! {
    pub struct GlobalVarKey = u32;
}
index_vec::define_index_type! {
    pub struct DimVarKey = u32;
}

// From typing/scope.rs
index_vec::define_index_type! {
    pub struct ModuleFnKey = u32;
}

// From typing/contract.rs
index_vec::define_index_type! {
    pub struct ContractKey = u32;
}
index_vec::define_index_type! {
    pub struct ResolvedContractKey = u32;
}

// From typing/functions.rs
index_vec::define_index_type! {
    pub struct ProgramFnKey = u32;
}
index_vec::define_index_type! {
    pub struct CallKey = u32;
}

// From typing/tst.rs
index_vec::define_index_type! {
    pub struct ChildFnKey = u32;
}

// From codegen/ir.rs
index_vec::define_index_type! {
    pub struct BlockKey = u32;
}
index_vec::define_index_type! {
    pub struct FunctionKey = u32;
}
index_vec::define_index_type! {
    pub struct PlaceKey = u32;
}
index_vec::define_index_type! {
    pub struct TypeKey = u32;
}
index_vec::define_index_type! {
    pub struct ConstantKey = u32;
}
index_vec::define_index_type! {
    pub struct StackSlotKey = u32;
}
