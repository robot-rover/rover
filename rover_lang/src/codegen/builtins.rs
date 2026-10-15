use cranelift::{
    codegen::ir::{
        AbiParam, FuncRef, InstBuilder, Value,
        condcodes::{FloatCC, IntCC},
    },
    module::Module,
};

use crate::{
    Scalar,
    builtins::{BinaryNumeric, Builtin, CompareKind, UnaryNumeric},
    codegen::{
        runtime::{RuntimeFn, declare_builtin},
        translate::FunctionTranslator,
    },
    tst,
};

impl<'a> FunctionTranslator<'a> {
    pub fn translate_builtin(&mut self, builtin: Builtin, args: &[tst::Expression]) -> Value {
        match builtin {
            Builtin::Print => {
                let [arg] = args else { panic!() };
                match arg.typ.scalar {
                    Scalar::String => {
                        let mut sig = self.module.make_signature();
                        let pointer = self.module.target_config().pointer_type();
                        sig.params.push(AbiParam::new(pointer));
                        sig.returns.push(AbiParam::new(pointer));

                        let arg_vals = vec![self.translate_expr(arg)];
                        let fn_ref = self.get_runtime_fn_ref(RuntimeFn::Puts);
                        let call = self.builder.ins().call(fn_ref, &arg_vals);
                        self.builder.inst_results(call)[0]
                    }
                    _ => unimplemented!("write is only implemented for string"),
                }
            }
            Builtin::BinaryNumeric { kind, integral } => {
                let [lhs_expr, rhs_expr] = args else { panic!() };
                let lhs = self.translate_expr(lhs_expr);
                let rhs = self.translate_expr(rhs_expr);

                // TODO: handle overflow
                let ins = self.builder.ins();
                match (kind, integral) {
                    (BinaryNumeric::Add, true) => ins.iadd(lhs, rhs),
                    (BinaryNumeric::Add, false) => ins.fadd(lhs, rhs),
                    (BinaryNumeric::Subtract, true) => ins.isub(lhs, rhs),
                    (BinaryNumeric::Subtract, false) => ins.fsub(lhs, rhs),
                    (BinaryNumeric::Multiply, true) => ins.imul(lhs, rhs),
                    (BinaryNumeric::Multiply, false) => ins.fmul(lhs, rhs),
                    (BinaryNumeric::Divide, true) => ins.sdiv(lhs, rhs),
                    (BinaryNumeric::Divide, false) => ins.fdiv(lhs, rhs),
                    (BinaryNumeric::Compare { kind, invert }, true) => {
                        let cond = match (kind, invert) {
                            (CompareKind::Less, false) => IntCC::SignedLessThan,
                            (CompareKind::Less, true) => IntCC::SignedGreaterThanOrEqual,
                            (CompareKind::Greater, false) => IntCC::SignedGreaterThan,
                            (CompareKind::Greater, true) => IntCC::SignedLessThanOrEqual,
                            (CompareKind::Equal, false) => IntCC::Equal,
                            (CompareKind::Equal, true) => IntCC::NotEqual,
                        };
                        ins.icmp(cond, lhs, rhs)
                    }
                    (BinaryNumeric::Compare { kind, invert }, false) => {
                        let cond = match (kind, invert) {
                            (CompareKind::Less, false) => FloatCC::LessThan,
                            (CompareKind::Less, true) => FloatCC::GreaterThanOrEqual,
                            (CompareKind::Greater, false) => FloatCC::GreaterThan,
                            (CompareKind::Greater, true) => FloatCC::LessThanOrEqual,
                            (CompareKind::Equal, false) => FloatCC::Equal,
                            (CompareKind::Equal, true) => FloatCC::OrderedNotEqual,
                        };
                        ins.fcmp(cond, lhs, rhs)
                    }
                }
            }
            Builtin::UnaryNumeric { kind, integral } => {
                let [arg] = args else { panic!() };
                let val = self.translate_expr(arg);
                match (kind, integral) {
                    (UnaryNumeric::Identity, _) => val,
                    (UnaryNumeric::Negate, true) => self.builder.ins().ineg(val),
                    (UnaryNumeric::Negate, false) => self.builder.ins().fneg(val),
                }
            }
            Builtin::Not => {
                let [arg] = args else { panic!() };
                let val = self.translate_expr(arg);
                self.builder.ins().bnot(val)
            }
            Builtin::StringEqual { negate: _ } => unimplemented!(),
        }
    }

    fn get_runtime_fn_ref(&mut self, runtime_fn: RuntimeFn) -> FuncRef {
        *self.runtime_local_ids[runtime_fn].get_or_insert_with(|| {
            let id = *self.runtime_ids[runtime_fn]
                .get_or_insert_with(|| declare_builtin(runtime_fn, self.module));
            self.module.declare_func_in_func(id, &mut self.builder.func)
        })
    }
}
