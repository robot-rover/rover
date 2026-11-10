use std::{fmt::{Debug, Display}, sync::atomic::AtomicBool};

use owo_colors::{OwoColorize, Stream::Stdout, colors::css::DimGrey};

use crate::{builtins::{BinaryNumeric, Builtin, CompareKind, UnaryNumeric}, codegen::{ir::{CallTarget, Function, Immediate, Index, Instr, Literal, Program, TermInstr}, type_lowering::RtType}, indices::PlaceKey};

pub static ENABLE_COLORS: AtomicBool = AtomicBool::new(false);

impl Debug for RtType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RtType::Unit => write!(f, "()"),
            RtType::Primitive(prim) => write!(f, "{}", prim),
            RtType::DynArray(rt_type, n_dims) => {
                if *n_dims > 0 {
                    write!(f, "{:?}[{}]", rt_type, n_dims)
                } else {
                    write!(f, "&{:?}", rt_type)
                }
            },
        }
    }
}

impl Display for Immediate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Immediate::Int(i) => write!(f, "{i}"),
            Immediate::Float(r) => write!(f, "{r}"),
            Immediate::Boolean(b) => write!(f, "{b}"),
            Immediate::Unit => write!(f, "()"),
        }
    }
}

impl Display for Literal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Literal::String(s) = self;
        write!(f, "\"{}\"", s)
    }
}

struct FmtPlace<'a>(&'a Function, PlaceKey);
impl<'a> Display for FmtPlace<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if ENABLE_COLORS.load(std::sync::atomic::Ordering::Relaxed) {
            write!(f, "p{}{}{:?}", self.1.raw(), ": ".fg::<DimGrey>(), self.0.types[self.0.places[self.1]].fg::<DimGrey>())
        } else {
            write!(f, "p{}: {:?}", self.1.raw(), self.0.types[self.0.places[self.1]])
        }
    }
}

impl Display for CallTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CallTarget::Builtin(builtin) => write!(f, "{}", builtin),
            // TODO: make this better w/ a reference to Program
            CallTarget::Program(function_key) => write!(f, "fn_{}", function_key.raw()),
        }
    }
}

impl Display for Builtin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Builtin::Print => write!(f, "write"),
            Builtin::BinaryNumeric { kind, integral } => {
                let prefix = if integral { 'i' } else { 'f' };
                let name = match kind {
                    BinaryNumeric::Add => "add",
                    BinaryNumeric::Subtract => "sub",
                    BinaryNumeric::Multiply => "mul",
                    BinaryNumeric::Divide => "div",
                    BinaryNumeric::Compare { kind: CompareKind::Less, invert: false } => "`<`",
                    BinaryNumeric::Compare { kind: CompareKind::Less, invert: true } => "`>=`",
                    BinaryNumeric::Compare { kind: CompareKind::Equal, invert: false } => "`=`",
                    BinaryNumeric::Compare { kind: CompareKind::Equal, invert: true } => "`!=`",
                    BinaryNumeric::Compare { kind: CompareKind::Greater, invert: false } => "`>`",
                    BinaryNumeric::Compare { kind: CompareKind::Greater, invert: true } => "`<=`",
                };
                write!(f, "{}{}", prefix, name)
            },
            Builtin::UnaryNumeric { kind, integral } => {
                let prefix = if integral { 'i' } else { 'f' };
                let name = match kind {
                    UnaryNumeric::Identity => "id",
                    UnaryNumeric::Negate => "neg",
                };
                write!(f, "{}{}", prefix, name)
            },
            Builtin::Not => write!(f, "!"),
            Builtin::StringEqual { .. } => todo!(),
        }
    }
}

struct FmtIndex<'a>(&'a Function, Index);
impl<'a> Display for FmtIndex<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.1 {
            Index::Select(place_key) => write!(f, "{}", FmtPlace(self.0, place_key)),
            Index::Slice(start, stop) => {
                if let Some(start) = start { write!(f, "{}", FmtPlace(self.0, start))?; }
                write!(f, ":")?;
                if let Some(stop) = stop { write!(f, "{}", FmtPlace(self.0, stop))?; }
                Ok(())
            }
            Index::Broadcast => write!(f, "."),
        }
    }
}

struct FmtInstr<'a>(&'a Function, &'a Instr);
impl<'a> Display for FmtInstr<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.1 {
            Instr::Constant(ck, pk)
                => write!(f, "{} <- {} (c{})", FmtPlace(self.0, *pk), self.0.constants[*ck], ck.raw()),
            Instr::Immediate(imm, pk)
                => write!(f, "{} <- {}", FmtPlace(self.0, *pk), imm),
            Instr::Move { src, dest }
                => write!(f, "{} <- {}", FmtPlace(self.0, *dest), FmtPlace(self.0, *src)),
            Instr::Store { src, arr }
                => write!(f, "*({}) <- {}", FmtPlace(self.0, *arr), FmtPlace(self.0, *src)),
            Instr::Load { arr, dest }
                => write!(f, "{} <- *({})", FmtPlace(self.0, *dest), FmtPlace(self.0, *arr)),
            Instr::Call { func, args, dest } => {
                write!(f, "{} <- {}(", FmtPlace(self.0, *dest), func)?;
                for (idx, pk) in args.iter().enumerate() {
                    write!(f, "{}", FmtPlace(self.0, *pk))?;
                    if idx + 1 < args.len() {
                        write!(f, ", ")?;
                    }
                }
                write!(f, ")")
            }
            Instr::Alloc { lengths, dest } => {
                write!(f, "{} <- alloc", FmtPlace(self.0, *dest))?;
                if !lengths.is_empty() {
                    write!(f, " [")?;
                    for (idx, pk) in lengths.iter().enumerate() {
                        write!(f, "{}", FmtPlace(self.0, *pk))?;
                        if idx + 1 < lengths.len() {
                            write!(f, ", ")?;
                        }
                    }
                    write!(f, "]")?;
                }
                Ok(())
            }
            Instr::Index { arr, dim, index, dest } => {
                write!(f, "{} <- ({})[", FmtPlace(self.0, *dest), FmtPlace(self.0, *arr))?;
                for _ in 0..*dim {
                    write!(f, ":, ")?;
                }
                write!(f, "{}]", FmtIndex(self.0, *index))
            }
            Instr::Len { arr, dim, dest }
                => write!(f, "{} <- len({}, {})", FmtPlace(self.0, *dest), FmtPlace(self.0, *arr), *dim),
            Instr::Assert(pk) => write!(f, "assert {}", FmtPlace(self.0, *pk)),
        }
    }
}

struct FmtTerm<'a>(&'a Function, &'a TermInstr);
impl<'a> Display for FmtTerm<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.1 {
            TermInstr::Return => write!(f, "ret"),
            TermInstr::Jump(block_key) => write!(f, "jmp B{}", block_key.raw()),
            TermInstr::Branch { cond, true_block, false_block }
                => write!(f, "br ({}) ? B{} : B{}", FmtPlace(self.0, *cond), true_block.raw(), false_block.raw()),
            TermInstr::Trap => write!(f, "trap"),
        }
    }
}

impl Display for Function {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kw = if self.is_pure { "func" } else { "proc" };
        write!(f, "{} {}(", kw, self.name)?;
        for (idx, (arg_name, arg_tk)) in self.args.iter().enumerate() {
            write!(f, "{}: {:?}", arg_name.name, self.types[*arg_tk])?;
            if idx + 1 < self.args.len() {
                write!(f, ", ")?;
            }
        }
        write!(f, ") -> {:?}", self.types[self.ret_type])?;
        if f.alternate() {
            writeln!(f, "{{")?;
            if !self.constants.is_empty() {
                writeln!(f, "  constants:")?;
                for (idx, c) in self.constants.iter_enumerated() {
                    writeln!(f, "    c{}: {}", idx.raw(), c)?;
                }
            }
            if !self.places.is_empty() {
                writeln!(f, "  places:")?;
                for pk in self.places.indices() {
                    writeln!(f, "    {}", FmtPlace(self, pk))?;
                }
            }

            for (idx, block) in self.body.iter_enumerated() {
                writeln!(f, "  B{}:", idx.raw())?;
                for instr in &block.instructions {
                    writeln!(f, "    {}", FmtInstr(self, instr))?;
                }
                if let Some(term) = &block.terminator {
                    writeln!(f, "    {}", FmtTerm(self, term))?;
                } else {
                    writeln!(f, "    <missing>")?;
                }
            }
        }

        Ok(())
    }
}

