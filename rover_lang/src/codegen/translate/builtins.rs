use cranelift::{codegen::ir::{AbiParam, InstBuilder, Value}, module::{Linkage, Module}};

use crate::{Scalar, builtins::Builtin, codegen::translate::FunctionTranslator, tst};

impl<'a> FunctionTranslator<'a> {
    pub fn translate_builtin(&mut self, builtin: Builtin, args: &[tst::Expression]) -> Value {
        let arg_vals = args.iter().map(|arg| self.translate_expr(arg)).collect::<Vec<_>>();

        match builtin {
            Builtin::Print => {
                let [arg] = args else { panic!() };
                assert_eq!(arg.typ.dims.len(), 0);
                match arg.typ.scalar {
                    Scalar::Top => todo!(),
                    Scalar::Integral => todo!(),
                    Scalar::Rational => todo!(),
                    Scalar::String => {
                        let mut sig = self.module.make_signature();
                        let pointer = self.module.target_config().pointer_type();
                        sig.params.push(AbiParam::new(pointer));
                        sig.returns.push(AbiParam::new(pointer));

                        let callee = self.module.declare_function("puts", Linkage::Import, &sig).unwrap();
                        let local_callee = self.module.declare_func_in_func(callee, self.builder.func);

                        let call = self.builder.ins().call(local_callee, &arg_vals);
                        self.builder.inst_results(call)[0]
                    },
                    Scalar::Boolean => todo!(),
                    Scalar::TyVar(_) => todo!(),
                    Scalar::Unit => todo!(),
                }
            },
            Builtin::Add => todo!(),
            Builtin::Subtract => todo!(),
            Builtin::Multiply => todo!(),
            Builtin::Divide => todo!(),
            Builtin::Equal => todo!(),
            Builtin::NotEqual => todo!(),
            Builtin::Less => todo!(),
            Builtin::Greater => todo!(),
            Builtin::LessEqual => todo!(),
            Builtin::GreaterEqual => todo!(),
            Builtin::Not => todo!(),
        }
    }
}
