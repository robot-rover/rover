use cranelift::codegen::ir::{AbiParam, Type, types};

use crate::{ResolvedType, Scalar};

pub const INTEGRAL: Type = types::I64;
pub const RATIONAL: Type = types::F64;
pub const BOOLEAN: Type = types::I32;
pub const FALSE: i32 = 0;
pub const TRUE: i32 = -1;

pub fn lower_type(ty: &ResolvedType) -> Option<Type> {
    let scalar = match ty.scalar {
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
