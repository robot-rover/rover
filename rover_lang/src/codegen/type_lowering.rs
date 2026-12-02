use cranelift_codegen::ir::{AbiParam, Type, Value, types};
use cranelift_frontend::{FunctionBuilder, Variable};
use itertools::Itertools;
use serde::{Deserialize, Serialize};

use crate::{Dim, ResolvedType, Scalar, VariableRef, codegen::ir::translate::{FunctionTranslator, MonoCall}, indices::{DimVarKey, PlaceKey}};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum RtTyDim {
    Place(PlaceKey),
    Const(u32),
    Dynamic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RtDim<V> {
    Static,
    Dynamic(V),
}

impl<V> RtDim<V> {
    fn to_op(self) -> Option<V> {
        match self {
            RtDim::Static => None,
            RtDim::Dynamic(v) => Some(v),
        }
    }
}

#[derive(Clone, Debug)]
pub struct RtArray {
    pub meta: Variable,
    pub start: Variable,
    pub dims: Vec<RtDim<Variable>>,
}

impl RtArray {
    pub fn define(
        &self,
        builder: &mut FunctionBuilder,
        meta: Value,
        start: Value,
        dims: &[Value],
    ) {
        builder.def_var(self.meta, meta);
        builder.def_var(self.start, start);
        for (var, &val) in self.dims.iter().cloned().filter_map(RtDim::to_op).zip_eq(dims) {
            builder.def_var(var, val);
        }
    }
}

#[derive(Clone, Debug)]
pub enum RtVal {
    Unit,
    Primitive(Variable),
    DynArray(RtArray),
}

impl RtVal {
    pub fn new(builder: &mut FunctionBuilder, ty: &RtType, pointer_type: Type) -> RtVal {
        match ty {
            RtType::Unit => RtVal::Unit,
            &RtType::Primitive(ty) => RtVal::Primitive(builder.declare_var(ty)),
            RtType::DynArray(_, ty_dims) => {
                let meta = builder.declare_var(pointer_type);
                let start = builder.declare_var(pointer_type);
                let dims = ty_dims.iter()
                    .map(|d| {
                        match d {
                            RtTyDim::Dynamic => RtDim::Dynamic(builder.declare_var(pointer_type)),
                            _ => RtDim::Static,
                        }
                    })
                    .collect();
                RtVal::DynArray(RtArray { meta, start, dims })
            }
        }
    }

    pub fn to_vars(&self) -> Vec<Variable> {
        match self {
            RtVal::Unit => vec![],
            &RtVal::Primitive(var) => vec![var],
            RtVal::DynArray(RtArray { meta, start, dims }) => {
                let mut vals = vec![*meta, *start];
                vals.extend(dims.iter().filter_map(|&d| match d {
                    RtDim::Dynamic(v) => Some(v),
                    RtDim::Static => None,
                }));
                vals
            }
        }
    }

    pub fn define(&self, builder: &mut FunctionBuilder, values: &[Value]) {
        match (self, values) {
            (RtVal::Unit, []) => {}
            (RtVal::Primitive(var), [val]) => builder.def_var(*var, *val),
            (RtVal::DynArray(arr), [meta, start, rest @ ..]) => {
                arr.define(builder, *meta, *start, rest);
            }
            _ => panic!(),
        }
    }

    pub fn unwrap_prim(&self) -> Variable {
        if let &RtVal::Primitive(var) = self {
            var
        } else {
            panic!()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum RtType {
    Unit,
    Primitive(Type),
    // Pointer,
    // Array { element: Box<RtType>, length: u32 },
    DynArray(Box<RtType>, Vec<RtTyDim>),
}

impl RtType {
    pub fn rt_layout(&self, pointer_type: Type) -> Layout {
        match self {
            &RtType::Unit => Layout::zst(),
            &RtType::Primitive(cl_type) => Layout::of(cl_type),
            // &RtType::Pointer => Layout::of(pointer_type),
            // RtType::Array { element, length } => {
            //     let mut layout = element.rt_layout(pointer_type);
            //     layout.size *= *length;
            //     layout
            // }
            RtType::DynArray(_, _) => {
                let mut ptr = Layout::of(pointer_type);
                ptr.size *= 2;
                ptr
            }
        }
    }

    pub fn needs_slot(&self) -> bool {
        match self {
            RtType::Unit | RtType::Primitive(_) | RtType::DynArray(_, _) => false,
        }
    }

    pub fn to_cl_type(&self, pointer_type: Type) -> Vec<Type> {
        match self {
            RtType::Unit => vec![],
            &RtType::Primitive(t) => vec![t],
            // RtType::Pointer => vec![pointer_type],
            // TODO: allow SOA
            RtType::DynArray(_, _) => vec![pointer_type; 2],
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
            (RtType::DynArray(_, ty_dims), RtVal::DynArray(RtArray { .. })) => true,
            _ => false,
        }
    }

    pub fn unwrap_prim(&self) -> Type {
        match self {
            &RtType::Primitive(ty) => ty,
            _ => panic!(),
        }
    }

    pub fn unwrap_arr(&self) -> (&RtType, &Vec<RtTyDim>) {
        match self {
            RtType::DynArray(ty, dims) => (&ty, dims),
            _ => panic!(),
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
pub const BOOLEAN: Type = types::I8;

pub const FALSE: i64 = 0;
pub const TRUE: i64 = 1;

pub trait ToRtType {
    fn to_rt_type(&self, builder: &FunctionTranslator) -> RtType;
}

impl ToRtType for ResolvedType {
    fn to_rt_type(&self, builder: &FunctionTranslator) -> RtType {
        let scalar = match self.scalar {
            Scalar::TyVar(idx) => builder.mono_call.pfc.generics[idx as usize],
            other => other,
        };

        let element = match scalar {
            Scalar::Top | Scalar::TyVar(_) => panic!(),
            Scalar::Integral => RtType::Primitive(INTEGRAL),
            Scalar::Rational => RtType::Primitive(RATIONAL),
            Scalar::String => {
                // let elem = RtType::Primitive(CHAR_FRAGMENT);
                // RtType::DynArray(elem.into(), 1)
                todo!()
            }
            Scalar::Boolean => RtType::Primitive(BOOLEAN),
            Scalar::Unit => return RtType::Unit,
        };

        if self.get_dims().is_empty() {
            return element;
        }

        let subst_dims = self
            .get_dims()
            .iter()
            .map(|&d| match d {
                Dim::Variable(VariableRef::Dim(dvk)) => RtTyDim::Place(builder.dim_place(dvk)),
                Dim::Variable(VariableRef::Local(lvk)) => RtTyDim::Place(builder.get_place_of_local(lvk)),
                Dim::Variable(VariableRef::Global(_gvk)) => todo!(),
                Dim::Top => panic!(),
                Dim::Constant(n) => RtTyDim::Const(n),
                Dim::Dynamic => todo!(),
            })
            .collect::<Vec<_>>();

        RtType::DynArray(element.into(), subst_dims)
    }
}

impl ToRtType for Scalar {
    fn to_rt_type(&self, builder: &FunctionTranslator) -> RtType {
        let scalar = match *self {
            Scalar::TyVar(idx) => builder.mono_call.pfc.generics[idx as usize],
            other => other,
        };

        match scalar {
            Scalar::Top | Scalar::TyVar(_) => panic!(),
            Scalar::Integral => RtType::Primitive(INTEGRAL),
            Scalar::Rational => RtType::Primitive(RATIONAL),
            Scalar::String => {
                let elem = RtType::Primitive(CHAR_FRAGMENT);
                // RtType::DynArray(elem.into(), 1)
                todo!()
            }
            Scalar::Boolean => RtType::Primitive(BOOLEAN),
            Scalar::Unit => return RtType::Unit,
        }
    }
}

impl ToRtType for Type {
    fn to_rt_type(&self, _builder: &FunctionTranslator) -> RtType {
        RtType::Primitive(*self)
    }
}

impl ToRtType for RtType {
    fn to_rt_type(&self, _builder: &FunctionTranslator) -> RtType {
        self.clone()
    }
}

// pub struct Pointer;
// impl ToRtType for Pointer {
//     fn to_rt_type(&self, mono_call: &MonoCall) -> RtType {
//         RtType::Pointer
//     }
// }
