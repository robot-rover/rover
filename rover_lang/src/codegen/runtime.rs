use cranelift::{codegen::{ir::{AbiParam, FuncRef, Signature, Type}, isa::CallConv}, module::{FuncId, Linkage, Module}};

// TODO: I need a better way of determining this if we aren't
// compiling for the host
fn c_int() -> Type {
    Type::int_with_byte_size(size_of::<libc::c_int>() as u16).unwrap()
}

fn c_pointer(module: &impl Module) -> Type {
    module.target_config().pointer_type()
}

#[derive(Default)]
pub struct Runtime {
    puts_ref: Option<FuncId>,
}

const PUTS: &str = "puts";

impl Runtime {
    pub fn puts(&mut self, module: &mut impl Module) -> FuncId {
        *self.puts_ref.get_or_insert_with(|| {
            let mut signature = module.make_signature();
            signature.params = vec![AbiParam::new(c_pointer(module))];
            signature.returns = vec![AbiParam::new(c_int())];
            let id = module.declare_function(PUTS, Linkage::Import, &signature).unwrap();

            id
        })
    }
}

pub fn symbols() -> Vec<(&'static str, *const u8)> {
    vec![
        // (PUTS, libc::puts as *const u8),
        (PUTS, libc::puts as *const u8),
    ]
}

