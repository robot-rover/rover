use std::assert_matches;

use cranelift_codegen::ir::{
    AbiParam, FuncRef, InstBuilder,
    condcodes::{FloatCC, IntCC},
};
use cranelift_module::Module;
use itertools::Itertools;

use crate::{
    builtins::{BinaryNumeric, Builtin, CompareKind, UnaryNumeric},
    codegen::{
        backend::FunctionTranslator,
        runtime::{RuntimeFn, declare_builtin},
        type_lowering::{RtArray, RtVal},
    },
    indices::PlaceKey,
};

impl<'a> FunctionTranslator<'a> {
    pub fn translate_builtin(&mut self, builtin: Builtin, args: &[PlaceKey], dest: PlaceKey) {
        let args = args.iter().map(|&p| &self.vars[p]).collect_vec();
        match builtin {
            Builtin::Print => {
                let [arg] = *args else { panic!() };

                // TODO: awful typechecking hack
                let RtVal::DynArray(RtArray {
                    meta: _,
                    start,
                    dims: _,
                }) = dbg!(arg)
                else {
                    unimplemented!("Print is only for strings")
                };

                // TODO: cache this signature?
                let mut sig = self.module.make_signature();
                let pointer = self.module.target_config().pointer_type();
                sig.params.push(AbiParam::new(pointer));
                sig.returns.push(AbiParam::new(pointer));

                let ptr = self.builder.use_var(*start);
                let fn_ref = self.get_runtime_fn_ref(RuntimeFn::Puts);
                self.builder.ins().call(fn_ref, &[ptr]);
                assert_matches!(self.vars[dest], RtVal::Unit);
            }
            Builtin::BinaryNumeric { kind, integral } => {
                let [lhs, rhs] = *args else { panic!() };
                let &RtVal::Primitive(lhs) = lhs else {
                    panic!()
                };
                let &RtVal::Primitive(rhs) = rhs else {
                    panic!()
                };

                let lhs = self.builder.use_var(lhs);
                let rhs = self.builder.use_var(rhs);

                // TODO: handle overflow
                let ins = self.builder.ins();
                let result = match (kind, integral) {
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
                };
                dbg!(builtin);
                self.vars[dest].define(&mut self.builder, &[result]);
            }
            Builtin::UnaryNumeric { kind, integral } => {
                let [arg] = *args else { panic!() };
                let &RtVal::Primitive(arg) = arg else {
                    panic!()
                };
                let arg = self.builder.use_var(arg);

                let result = match (kind, integral) {
                    (UnaryNumeric::Identity, _) => arg,
                    (UnaryNumeric::Negate, true) => self.builder.ins().ineg(arg),
                    (UnaryNumeric::Negate, false) => self.builder.ins().fneg(arg),
                };

                self.vars[dest].define(&mut self.builder, &[result]);
            }
            Builtin::Not => {
                let [arg] = *args else { panic!() };
                let &RtVal::Primitive(arg) = arg else {
                    panic!()
                };
                let arg = self.builder.use_var(arg);
                let result = self.builder.ins().bnot(arg);
                self.vars[dest].define(&mut self.builder, &[result]);
            }
            Builtin::StringEqual { negate: _ } => unimplemented!(),
        }
    }

    pub fn get_runtime_fn_ref(&mut self, runtime_fn: RuntimeFn) -> FuncRef {
        *self.runtime_local_ids[runtime_fn].get_or_insert_with(|| {
            let id = *self.runtime_ids[runtime_fn]
                .get_or_insert_with(|| declare_builtin(runtime_fn, self.module));
            self.module.declare_func_in_func(id, &mut self.builder.func)
        })
    }
}
