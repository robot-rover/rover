use cranelift_codegen::ir::{AbiParam, StackSlotData, StackSlotKind, Type, Value, types};
use itertools::Itertools;
use serde::{Deserialize, Serialize};

use crate::{Dim, ResolvedType, Scalar, codegen::ir::translate::MonoCall};

#[derive(Clone, Copy, Debug)]
pub enum RtVal {
    Unit,
    Primitive(Value),
    AggregatePointer(Value),
    DynArray { len: Value, ptr: Value },
}

impl RtVal {
    pub fn new(value: &[Value], ty: &RtType) -> Self {
        match (ty, value) {
            (RtType::Unit, &[]) => RtVal::Unit,
            (RtType::Primitive(_), &[val]) => RtVal::Primitive(val),
            (RtType::Array { .. }, &[val]) => RtVal::AggregatePointer(val),
            (RtType::DynArray { .. }, &[len, ptr]) => RtVal::DynArray { len, ptr },
            _ => unreachable!(),
        }
    }

    pub fn to_vals(self) -> Vec<Value> {
        match self {
            RtVal::Unit => vec![],
            RtVal::Primitive(value) => vec![value],
            RtVal::AggregatePointer(value) => vec![value],
            RtVal::DynArray { len, ptr } => vec![len, ptr],
        }
    }
}

impl TryFrom<RtVal> for Value {
    type Error = ();

    fn try_from(value: RtVal) -> Result<Self, Self::Error> {
        match value {
            RtVal::Unit | RtVal::DynArray { .. } => Err(()),
            RtVal::Primitive(value) => Ok(value),
            RtVal::AggregatePointer(value) => Ok(value),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq, Hash)]
pub enum RtType {
    Unit,
    Primitive(Type),
    Array { element: Box<RtType>, length: u32 },
    DynArray(Box<RtType>),
}

impl RtType {
    pub fn rt_layout(&self, pointer_type: Type) -> Layout {
        match self {
            &RtType::Unit => Layout::zst(),
            &RtType::Primitive(cl_type) => Layout::of(cl_type),
            RtType::Array { element, length } => {
                let mut layout = element.rt_layout(pointer_type);
                layout.size *= *length;
                layout
            }
            RtType::DynArray(_rt_type) => Layout::of(pointer_type),
        }
    }

    pub fn needs_slot(&self) -> bool {
        match self {
            RtType::Unit | RtType::Primitive(_) => false,
            RtType::Array { .. } | RtType::DynArray(_) => true,
        }
    }

    pub fn to_cl_type(&self, pointer_type: Type) -> Vec<Type> {
        match self {
            RtType::Unit => vec![],
            &RtType::Primitive(t) => vec![t],
            // TODO: allow SOA
            RtType::Array { .. } => vec![pointer_type],
            RtType::DynArray(_) => vec![pointer_type; 2],
        }
    }

    pub fn to_abi_param(&self, pointer_type: Type) -> Vec<AbiParam> {
        self.to_cl_type(pointer_type)
            .into_iter()
            .map(AbiParam::new)
            .collect()
    }

    pub fn value_valid(&self, value: RtVal) -> bool {
        match (self, value) {
            (RtType::Unit, RtVal::Unit) => true,
            (RtType::Primitive(_), RtVal::Primitive(_)) => true,
            (RtType::Array { .. }, RtVal::AggregatePointer(_)) => true,
            (RtType::DynArray { .. }, RtVal::DynArray { .. }) => true,
            _ => false,
        }
    }

    pub fn stack_slot(&self, pointer_type: Type) -> StackSlotData {
        let layout = self.rt_layout(pointer_type);
        assert!(layout.size > 0);
        StackSlotData {
            kind: StackSlotKind::ExplicitSlot,
            size: layout.size,
            align_shift: layout.align_shift,
            key: None,
        }
    }
}

pub struct Layout {
    pub size: u32,
    pub align_shift: u8,
}

impl Layout {
    fn of(cl_type: Type) -> Self {
        let size = cl_type.bytes();
        Layout {
            size,
            align_shift: u8::try_from(size.ilog2()).unwrap(),
        }
    }

    fn zst() -> Self {
        Layout {
            size: 0,
            align_shift: 0,
        }
    }
}

pub const CHAR_FRAGMENT: Type = types::I8;
pub const INTEGRAL: Type = types::I64;
pub const RATIONAL: Type = types::F64;
pub const BOOLEAN: Type = types::I32;

pub const FALSE: i32 = 0;
pub const TRUE: i32 = 1;

impl MonoCall {
    pub fn lower_type(&self, ty: &ResolvedType) -> RtType {
        let scalar = match ty.scalar {
            Scalar::TyVar(idx) => self.pfc.generics[idx as usize],
            other => other,
        };

        let mut element = match scalar {
            Scalar::Top | Scalar::TyVar(_) => panic!(),
            Scalar::Integral => RtType::Primitive(INTEGRAL),
            Scalar::Rational => RtType::Primitive(RATIONAL),
            Scalar::String => {
                let elem = RtType::Primitive(CHAR_FRAGMENT);
                RtType::DynArray(elem.into())
            }
            Scalar::Boolean => RtType::Primitive(BOOLEAN),
            Scalar::Unit => return RtType::Unit,
        };

        let subst_dims = ty
            .dims
            .iter()
            .map(|&d| match d {
                Dim::Variable(idx) =>self.pfc.dims[idx as usize],
                other => other,
            }).collect::<Vec<_>>();

        for dim in subst_dims.iter().rev() {
            element = match dim {
                Dim::Top | Dim::Variable(_) => panic!(),
                Dim::Constant(new_len) => {
                    match element {
                        RtType::Array { element, length } => {
                            let length = length * new_len;
                            RtType::Array { element, length }
                        }
                        other => RtType::Array { element: other.into(), length: *new_len },
                    }
                },
                Dim::Dynamic => RtType::DynArray(element.into()),
            };
        }

        element
    }
}
