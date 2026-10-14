use cranelift::codegen::ir::{AbiParam, StackSlotData, StackSlotKind, Type, types};
use itertools::Itertools;

use crate::{Dim, ResolvedType, Scalar, tst::ProgramFnCall};

pub enum RtType {
    Unit,
    Primitive(Type),
    Aggregate(Aggregate),
}

pub enum Aggregate {
    Array { element: Type, length: u32 },
    Struct,
}

impl RtType {
    pub fn to_abi_param(&self, pointer_type: Type) -> Option<AbiParam> {
        match self {
            RtType::Unit => None,
            &RtType::Primitive(t) => Some(AbiParam::new(t)),
            // TODO: allow SOA
            RtType::Aggregate(_) => Some(AbiParam::new(pointer_type)),
        }
    }
}

impl Aggregate {
    pub fn stack_slot(&self) -> StackSlotData {
        let (size, align_shift) = match self {
            &Aggregate::Array { element, length } => (
                element.bytes() * length,
                u8::try_from(element.bytes().ilog2()).unwrap(),
            ),
            Aggregate::Struct => todo!(),
        };
        StackSlotData {
            kind: StackSlotKind::ExplicitSlot,
            size,
            align_shift,
            key: None,
        }
    }
}

pub const INTEGRAL: Type = types::I64;
pub const RATIONAL: Type = types::F64;
pub const BOOLEAN: Type = types::I32;

pub const FALSE: i32 = 0;
pub const TRUE: i32 = 1;

pub fn lower_type(ty: &ResolvedType, pfk: &ProgramFnCall) -> RtType {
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
        Scalar::Unit => return RtType::Unit,
    };

    let arr_len_op = ty
        .dims
        .iter()
        .map(|&d| {
            let Dim::Constant(len) = d else { panic!() };
            u32::try_from(len).unwrap()
        })
        .product1();

    if let Some(length) = arr_len_op {
        RtType::Aggregate(Aggregate::Array {
            element: scalar,
            length,
        })
    } else {
        RtType::Primitive(scalar)
    }
}
