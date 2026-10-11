use cranelift::codegen::ir::{Type, types};

use crate::{ResolvedType, Scalar, tst::ProgramFnCall};

pub const INTEGRAL: Type = types::I64;
pub const RATIONAL: Type = types::F64;
pub const BOOLEAN: Type = types::I32;
pub const FALSE: i32 = 0;
pub const TRUE: i32 = 1;

pub fn lower_type(ty: &ResolvedType, pfk: &ProgramFnCall) -> Option<Type> {
    let concrete_ty = if let Scalar::TyVar(i) = ty.scalar {
        pfk.generics[i as usize]
    } else {
        ty.scalar
    };

    let scalar = match concrete_ty {
        Scalar::Top | Scalar::TyVar(_) => panic!(),
        Scalar::Integral => INTEGRAL,
        Scalar::Rational => RATIONAL,
        Scalar::String => panic!(),
        Scalar::Boolean => BOOLEAN,
        Scalar::Unit => return None,
    };

    assert!(ty.dims.is_empty());

    Some(scalar)
}
