//! Deterministic text for inspection. This is not a bytecode serialization.
use super::*;
use std::io::{self, Write};

fn suffix(ty: Ty) -> &'static str {
    match ty {
        Ty::Sum(..) => "sum",
        Ty::Enum(_) => "enum",
        Ty::Record(..) => "struct",
        Ty::Object(_) => "class",
        Ty::Weak(_) => "weak",
        Ty::Fixed(k) => k.numeric_name(),
        Ty::Int => "i64",
        Ty::Float => "f64",
        Ty::Bool => "bool",
        Ty::Char => "char",
        Ty::Str => "str",
        Ty::Json => "json",
        Ty::Nil => "nil",
        Ty::Task(_) => "task",
        Ty::Function(_) => "fn",
        Ty::Array(_) => "array",
        Ty::Text => "text",
        Ty::Slice(_) => "slice",
        Ty::TextSlice => "text_slice",
        Ty::MutSlice(_) => "mut_slice",
        Ty::Unknown => unreachable!("verified instances are concrete"),
    }
}

fn registers(out: &mut impl Write, args: &[Reg]) -> io::Result<()> {
    write!(out, "(")?;
    for (i, r) in args.iter().enumerate() {
        if i > 0 {
            write!(out, ", ")?;
        }
        write!(out, "r{r}")?;
    }
    write!(out, ")")
}

fn edge(out: &mut impl Write, e: &Edge) -> io::Result<()> {
    write!(out, "bb{}", e.target)?;
    if let Some(r) = e.argument {
        write!(out, "(r{r})")?;
    }
    Ok(())
}

fn operation(out: &mut impl Write, op: &Op<'_>, ty: Ty) -> io::Result<()> {
    match op {
        Op::Native(package, name) if package.starts_with('@') => {
            write!(out, "standard {}.{name}", &package[1..])
        }
        Op::Native(package, name) => write!(out, "native {package}.{name}"),
        Op::Pack(tag, Some(r)) => write!(out, "pack {tag} r{r}"),
        Op::Pack(tag, None) => write!(out, "pack {tag}"),
        Op::Unpack(r, tag) => write!(out, "unpack r{r} {tag}"),
        Op::IsCase(r, tag) => write!(out, "is_case r{r} {tag}"),
        Op::Construct(id, args) => {
            write!(out, "construct @{id}")?;
            registers(out, args)
        }
        Op::Field(p, i, _) => write!(out, "field s{}.{}.{}", p.scope, p.slot, i),
        Op::Update(p, i, r, _) => write!(out, "update s{}.{}.{}, r{r}", p.scope, p.slot, i),
        Op::Fixed(n) => write!(out, "const.{} {n}", suffix(ty)),
        Op::Cast(_, r) => write!(out, "cast.{} r{r}", suffix(ty)),
        Op::Constant(lit) => match lit {
            ExprKind::Variant(id, n) => write!(out, "variant @{id}.{n}"),
            ExprKind::Integer(n) => write!(out, "const.i64 {n}"),
            ExprKind::Float(n) => write!(out, "const.f64 {n:?}"),
            ExprKind::Char(ch) => write!(out, "const.char {ch:?}"),
            ExprKind::StringLit(s) => write!(out, "const.str {s:?}"),
            ExprKind::Boolean(b) => write!(out, "const.bool {b}"),
            ExprKind::Nil => write!(out, "const.nil"),
            _ => unreachable!("validated constant"),
        },
        Op::Take(p, _) => write!(out, "move s{}.{}", p.scope, p.slot),
        Op::Access(p) => write!(out, "access s{}.{}", p.scope, p.slot),
        Op::Builtin(op, args, field, _) => {
            write!(out, "{op:?}")?;
            if let Some(i) = field {
                write!(out, ".field({i})")?;
            }
            registers(out, args)
        }
        Op::Load(p) => write!(out, "load s{}.{}", p.scope, p.slot),
        Op::Closure(id) => write!(out, "closure fn#{id}"),
        Op::Unary(UnOp::Not, r) => write!(out, "not.bool r{r}"),
        Op::Unary(UnOp::Neg, r) if matches!(ty, Ty::Fixed(_)) => {
            write!(out, "neg.checked.{} r{r}", suffix(ty))
        }
        Op::Unary(UnOp::Neg, r) => write!(
            out,
            "neg.{} r{r}",
            if ty == Ty::Int { "checked.i64" } else { "f64" }
        ),
        Op::Binary(op, a, b) => {
            let name = match op {
                BinOp::Add if ty == Ty::Str => "concat",
                BinOp::Add => "add",
                BinOp::Sub => "sub",
                BinOp::Mul => "mul",
                BinOp::Div => "div",
                BinOp::Mod => "rem",
                BinOp::Eq => "eq",
                BinOp::NotEq => "ne",
                BinOp::Lt => "lt",
                BinOp::LtEq => "le",
                BinOp::Gt => "gt",
                BinOp::GtEq => "ge",
                BinOp::LogicalAnd | BinOp::LogicalOr => unreachable!("lowered to branches"),
            };
            write!(out, "{name}")?;
            if matches!(ty, Ty::Int | Ty::Fixed(_)) {
                write!(out, ".checked")?;
            }
            if ty != Ty::Bool {
                write!(out, ".{}", suffix(ty))?;
            }
            write!(out, " r{a}, r{b}")
        }
        Op::Virtual(base, name, args) => {
            write!(out, "dispatch @{base}.{name}")?;
            registers(out, args)
        }
        Op::Call {
            spawn,
            target,
            callee,
            args,
        } => {
            write!(
                out,
                "{} @{target} via r{callee}",
                if spawn.is_some() { "spawn" } else { "call" }
            )?;
            registers(out, args)
        }
    }
}

pub(super) fn write(
    plan: &Checked<'_>,
    module: &Module<'_>,
    out: &mut impl Write,
) -> io::Result<()> {
    for (id, def) in plan.records.iter().enumerate() {
        let keyword = if def.class { "class" } else { "struct" };
        writeln!(out, "{keyword} @{id} {} {:?}", def.name, def.fields)?;
    }
    for (id, f) in module {
        let name = f
            .definition
            .map_or("entry", |def| plan.definitions[def].name);
        if f.definition.is_some_and(|def| plan.definitions[def].public) {
            write!(out, "public ")?;
        }
        write!(out, "func @{id} {name}(")?;
        for (i, ty) in f.parameters.iter().enumerate() {
            if i > 0 {
                write!(out, ", ")?;
            }
            write!(out, "s{}.{i}: {ty}", f.root)?;
        }
        write!(out, ") -> {}", f.result)?;
        if let Some(def) = f.definition {
            write!(out, "  # fn#{def}")?;
        }
        writeln!(out)?;
        for (index, b) in f.blocks.iter().enumerate() {
            write!(out, "bb{index}")?;
            if let Some(r) = b.parameter {
                write!(out, "(r{r}: {})", f.registers[r])?;
            }
            writeln!(out, ":")?;
            for inst in &b.instructions {
                write!(out, "    ")?;
                match inst {
                    Instruction::Let(r, op) => {
                        let ty = f.registers[*r];
                        write!(out, "r{r}: {ty} = ")?;
                        operation(out, op, ty)?;
                    }
                    Instruction::Release(p) => write!(out, "drop s{}.{}", p.scope, p.slot)?,
                    Instruction::Discard(r) => write!(out, "drop r{r}")?,
                    Instruction::Store(p, r) => write!(out, "store s{}.{}, r{r}", p.scope, p.slot)?,
                    Instruction::Show(args, _) => {
                        write!(out, "show")?;
                        registers(out, args)?;
                    }
                }
                writeln!(out)?;
            }
            match b.end.as_ref().expect("verified terminator") {
                End::Jump(e) => {
                    write!(out, "    jump ")?;
                    edge(out, e)?;
                }
                End::Branch(r, yes, no) => {
                    write!(out, "    branch r{r}, ")?;
                    edge(out, yes)?;
                    write!(out, ", ")?;
                    edge(out, no)?;
                }
                End::Return(Some(r)) => write!(out, "    return r{r}")?,
                End::Return(None) => write!(out, "    return")?,
            }
            writeln!(out)?;
        }
        writeln!(out, "end")?;
    }
    out.flush()
}
