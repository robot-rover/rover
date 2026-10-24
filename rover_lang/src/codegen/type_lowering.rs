use cranelift_codegen::ir::{AbiParam, StackSlotData, StackSlotKind, Type, Value, types};
use itertools::Itertools;
use serde::{Deserialize, Serialize};

use crate::{Dim, ResolvedType, Scalar, codegen::ir::translate::MonoCall};

#[derive(Copy, Clone, Debug)]
pub struct RtDim {
    pub stride: Value,
    pub len: Value,
}

#[derive(Clone, Debug)]
pub struct RtArray {
    pub base: Value,
    pub offset: Value,
    pub dims: Vec<RtDim>,
}

#[derive(Clone, Debug)]
pub enum RtVal {
    Unit,
    Primitive(Value),
    // AggregatePointer(Value),
    DynArray(RtArray),
}

impl RtVal {
    pub fn new(value: &[Value], ty: &RtType) -> Self {
        match (ty, value) {
            (RtType::Unit, &[]) => RtVal::Unit,
            (RtType::Primitive(_), &[val]) => RtVal::Primitive(val),
            (RtType::DynArray(_, ty_dims), [base, offset, val_dims @ ..]) => {
                let (dim_pairs, extra) = val_dims.as_chunks::<2>();
                assert_eq!(extra.len(), 0);
                assert_eq!(dim_pairs.len(), *ty_dims as usize);
                let dims = dim_pairs.iter().map(|&[stride, len]| RtDim { stride, len }).collect();
                RtVal::DynArray(RtArray { base: *base, offset: *offset, dims })
            }
            _ => unreachable!(),
        }
    }

    pub fn to_vals(&self) -> Vec<Value> {
        match self {
            RtVal::Unit => vec![],
            &RtVal::Primitive(value) => vec![value],
            // &RtVal::AggregatePointer(value) => vec![value],
            RtVal::DynArray(RtArray { base, offset, dims }) => {
                let mut values = vec![*base, *offset];
                values.extend(dims.iter().flat_map(|&d| [d.stride, d.len]));
                values
            }
        }
    }

    pub fn unwrap_prim(&self) -> Value {
        if let &RtVal::Primitive(val) = self {
            val
        } else { panic!() }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq, Hash)]
pub enum RtType {
    Unit,
    Primitive(Type),
    // Array { element: Box<RtType>, length: u32 },
    DynArray(Box<RtType>, usize),
}

impl RtType {
    pub fn rt_layout(&self, pointer_type: Type) -> Layout {
        match self {
            &RtType::Unit => Layout::zst(),
            &RtType::Primitive(cl_type) => Layout::of(cl_type),
            // RtType::Array { element, length } => {
            //     let mut layout = element.rt_layout(pointer_type);
            //     layout.size *= *length;
            //     layout
            // }
            RtType::DynArray(_rt_type, dims) => {
                let mut ptr = Layout::of(pointer_type);
                ptr.size *= 2 * (*dims) + 2;
                ptr
            }
        }
    }

    pub fn needs_slot(&self) -> bool {
        match self {
            RtType::Unit | RtType::Primitive(_) => false,
            RtType::DynArray(_, _) => true,
        }
    }

    pub fn to_cl_type(&self, pointer_type: Type) -> Vec<Type> {
        match self {
            RtType::Unit => vec![],
            &RtType::Primitive(t) => vec![t],
            // TODO: allow SOA
            RtType::DynArray(_, dims) => vec![pointer_type; 2 + (*dims as usize)*2],
        }
    }

    pub fn to_abi_param(&self, pointer_type: Type) -> Vec<AbiParam> {
        self.to_cl_type(pointer_type)
            .into_iter()
            .map(AbiParam::new)
            .collect()
    }

    pub fn value_valid(&self, value: &RtVal) -> bool {
        match (self, value) {
            (RtType::Unit, RtVal::Unit) => true,
            (RtType::Primitive(_), RtVal::Primitive(_)) => true,
            (RtType::DynArray(_, ty_dims), RtVal::DynArray(RtArray { dims: val_dims, .. })) => *ty_dims == val_dims.len(),
            _ => false,
        }
    }

    // pub fn stack_slot(&self, pointer_type: Type) -> StackSlotData {
    //     let layout = self.rt_layout(pointer_type);
    //     assert!(layout.size > 0);
    //     StackSlotData {
    //         kind: StackSlotKind::ExplicitSlot,
    //         size: u32::try_from(layout.size).unwrap(),
    //         align_shift: layout.align_shift,
    //         key: None,
    //     }
    // }
}

pub struct Layout {
    pub size: usize,
    pub align_shift: u8,
}

impl Layout {
    fn of(cl_type: Type) -> Self {
        let size = cl_type.bytes() as usize;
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
                RtType::DynArray(elem.into(), 1)
            }
            Scalar::Boolean => RtType::Primitive(BOOLEAN),
            Scalar::Unit => return RtType::Unit,
        };

        if ty.dims.is_empty() {
            return element;
        }

        let subst_dims = ty
            .dims
            .iter()
            .map(|&d| match d {
                Dim::Variable(idx) =>self.pfc.dims[idx as usize],
                other => other,
            }).collect::<Vec<_>>();

        for dim in subst_dims.iter() {
            match dim {
                Dim::Top | Dim::Variable(_) => panic!(),
                _ => {},
            };
        }


        RtType::DynArray(element.into(), subst_dims.len())
    }
}
