use crate::{format::*, Verified};
use std::io::{self, Write};

fn args(out: &mut impl Write, slots: &[Id]) -> io::Result<()> {
    write!(out, "(")?;
    for (i, r) in slots.iter().enumerate() {
        if i > 0 {
            write!(out, ", ")?;
        }
        write!(out, "r{r}")?;
    }
    write!(out, ")")
}

fn edge(out: &mut impl Write, e: Edge) -> io::Result<()> {
    write!(out, "bb{}", e.target)?;
    if e.value != NONE {
        write!(out, "(r{})", e.value)?;
    }
    Ok(())
}

/// Display verified slots and operands, using the same block and instruction
/// numbers reported by the execution loop.
pub fn disassemble(program: &Verified, out: &mut impl Write) -> io::Result<()> {
    let m = program.module();
    let minor = m.minor();
    writeln!(out, "TBC 1.{minor}  entry @0")?;
    for (i, fields) in m.shapes.iter().enumerate() {
        let label = if minor >= 5 { "layout" } else { "struct" };
        writeln!(out, "{label} @{i} {fields:?}")?;
    }
    for (i, variants) in m.sums.iter().enumerate() {
        writeln!(out, "sum @{i} {variants:?}")?;
    }
    for (i, table) in m.dispatch.iter().enumerate() {
        writeln!(
            out,
            "dispatch @{i} {:?} -> {:?} {:?}",
            table.params, table.result, table.targets
        )?;
    }
    for (i, v) in m.constants.iter().enumerate() {
        writeln!(out, "#{i} = {v:?}")?;
    }
    for (i, f) in m.functions.iter().enumerate() {
        writeln!(
            out,
            "func @{i} {:?}/{} -> {:?}  slots {:?}",
            f.name, f.arity, f.result, f.slots
        )?;
        for (index, block) in f.blocks.iter().enumerate() {
            write!(out, "bb{index}")?;
            if block.param != NONE {
                write!(out, "(r{})", block.param)?;
            }
            writeln!(out, ":")?;
            for (ip, &Op { code, a, b, c }) in block.ops.iter().enumerate() {
                use Code::*;
                write!(out, "  {ip:04}  {code:?} ")?;
                match code {
                    Service => {
                        let s = crate::standard::Service::decode(b).unwrap().signature();
                        write!(out, "r{a}, {}.{}", s.module, s.name)?
                    }
                    Native => write!(out, "r{a}, #{b}.#{c}")?,
                    Const => write!(out, "r{a}, #{b}")?,
                    Yield | Drop => write!(out, "r{a}")?,
                    Pack if b == NONE => write!(out, "r{a}, unit, case {c}")?,
                    Pack | IsCase | Unpack => write!(out, "r{a}, r{b}, case {c}")?,
                    Field => write!(out, "r{a}, r{b}.{c}")?,
                    Update => write!(out, "r{a}.{b}, r{c}")?,
                    Downgrade | Alive | Upgrade | Construct | NewArray | NewText | CopyBuffer
                    | Len | Get | Set | Push | Borrow | BorrowMut | Range | SumRange | ArraySum
                    | Contains | Reverse | Sort => {
                        write!(out, "r{a}, ")?;
                        args(out, &f.lists[b as usize])?;
                        if c != 0 {
                            write!(out, " field {}", c - 1)?;
                        }
                    }
                    Await | Sleep | Cast | NegN | Take | Move | ToFloat | NegI | NegF | Not => {
                        write!(out, "r{a}, r{b}")?
                    }
                    Show => args(out, &f.lists[a as usize])?,
                    Spawn | Invoke | Call | Dispatch => {
                        write!(out, "r{a}, @{b}")?;
                        args(out, &f.lists[c as usize])?;
                    }
                    _ => write!(out, "r{a}, r{b}, r{c}")?,
                }
                writeln!(out)?;
            }
            write!(out, "  {:04}  ", block.ops.len())?;
            match block.end {
                End::Return(NONE) => write!(out, "Return")?,
                End::Return(r) => write!(out, "Return r{r}")?,
                End::Jump(e) => {
                    write!(out, "Jump ")?;
                    edge(out, e)?;
                }
                End::Branch(r, y, n) => {
                    write!(out, "Branch r{r}, ")?;
                    edge(out, y)?;
                    write!(out, ", ")?;
                    edge(out, n)?;
                }
            }
            writeln!(out)?;
        }
    }
    out.flush()
}
