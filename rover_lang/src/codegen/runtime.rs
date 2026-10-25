use cranelift_codegen::ir::{AbiParam, Type};
use cranelift_module::{FuncId, Linkage, Module};
use enum_map::{Enum, EnumMap, enum_map};

// TODO: I need a better way of determining this if we aren't
// compiling for the host
fn c_int() -> Type {
    Type::int_with_byte_size(size_of::<libc::c_int>() as u16).unwrap()
}

fn c_pointer(module: &impl Module) -> Type {
    module.target_config().pointer_type()
}

fn c_size_t(module: &impl Module) -> Type {
    // TODO: how to determine this?
    module.target_config().pointer_type()
}

#[derive(Copy, Clone, Debug, Enum)]
pub enum RuntimeFn {
    Puts,
    Malloc,
}

impl RuntimeFn {
    const fn name(&self) -> &'static str {
        match self {
            RuntimeFn::Puts => "puts",
            RuntimeFn::Malloc => "malloc",
        }
    }
}

pub struct Runtime {
    pub fn_ptrs: EnumMap<RuntimeFn, *const u8>,
}

impl Runtime {
    pub fn new() -> Self {
        let fn_ptrs = enum_map! {
            RuntimeFn::Puts => libc::puts as *const u8,
            RuntimeFn::Malloc => libc::malloc as *const u8,
        };

        Runtime { fn_ptrs }
    }

    pub fn symbols(&self) -> impl Iterator<Item = (&'static str, *const u8)> {
        self.fn_ptrs.iter().map(|(rf, &ptr)| (rf.name(), ptr))
    }
}

pub type RuntimeCache<T> = EnumMap<RuntimeFn, Option<T>>;

const PUTS: &str = "puts";

pub fn declare_builtin(rf: RuntimeFn, module: &mut impl Module) -> FuncId {
    let signature = match rf {
        RuntimeFn::Puts => {
            let mut signature = module.make_signature();
            signature.params = vec![AbiParam::new(c_pointer(module))];
            signature.returns = vec![AbiParam::new(c_int())];
            signature
        }
        RuntimeFn::Malloc => {
            let mut signature = module.make_signature();
            signature.params = vec![AbiParam::new(c_size_t(module))];
            signature.returns = vec![AbiParam::new(c_pointer(module))];
            signature
        }
    };
    module
        .declare_function(rf.name(), Linkage::Import, &signature)
        .unwrap()
}
