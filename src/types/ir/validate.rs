//! Check internal IR invariants independently of the lowering traversal.
use super::*;

pub(super) fn module(plan: &Checked<'_>, module: &Module<'_>) -> Result<(), String> {
    for (&index, f) in module {
        if plan.roots.get(index) != Some(&f.root)
            || plan.results.get(index) != Some(&Some(f.result))
            || f.result == Ty::Unknown
            || f.parameters.contains(&Ty::Unknown)
            || f.registers.contains(&Ty::Unknown)
        {
            return Err("unresolved or inconsistent signature".into());
        }
        if let Some(def) = f.definition {
            if plan.instances.get(&(def, f.parameters.clone())) != Some(&index) {
                return Err("mismatched specialization".into());
            }
        } else if index != 0 || !f.parameters.is_empty() {
            return Err("invalid entry signature".into());
        }
        function(plan, module, f).map_err(|e| format!("function {index}: {e}"))?;
    }
    if !module.contains_key(&0) {
        return Err("missing entry".into());
    }
    Ok(())
}

fn edges(end: &End) -> impl Iterator<Item = &Edge> {
    match end {
        End::Jump(e) => [Some(e), None],
        End::Branch(_, a, b) => [Some(a), Some(b)],
        End::Return(_) => [None, None],
    }
    .into_iter()
    .flatten()
}

// Compute immediate dominators in reverse postorder. Only one parent per
// block is stored, even for functions with many short-circuit expressions.
fn dominators(blocks: &[Block<'_>]) -> Result<Vec<usize>, String> {
    let count = blocks.len();
    if count == 0 || blocks[0].parameter.is_some() {
        return Err("invalid entry block".into());
    }
    let mut preds = vec![vec![]; count];
    let mut seen = vec![false; count];
    let mut order = Vec::new();
    let mut stack = vec![(0, false)];
    while let Some((id, visited)) = stack.pop() {
        if visited {
            order.push(id);
            continue;
        }
        if seen[id] {
            continue;
        }
        seen[id] = true;
        stack.push((id, true));
        for e in edges(blocks[id].end.as_ref().ok_or("missing terminator")?) {
            if e.target >= count || e.target == 0 {
                return Err("invalid edge target".into());
            }
            preds[e.target].push(id);
            stack.push((e.target, false));
        }
    }
    if order.len() != count {
        return Err("unreachable block".into());
    }
    order.reverse();
    let mut rank = vec![0; count];
    for (i, &id) in order.iter().enumerate() {
        rank[id] = i;
    }
    let mut parent = vec![usize::MAX; count];
    parent[0] = 0;
    loop {
        let mut changed = false;
        for &id in &order[1..] {
            let mut inputs = preds[id]
                .iter()
                .copied()
                .filter(|&p| parent[p] != usize::MAX);
            let mut common = inputs.next().ok_or("no reachable predecessor")?;
            for mut p in inputs {
                while common != p {
                    if rank[common] > rank[p] {
                        common = parent[common];
                    } else {
                        p = parent[p];
                    }
                }
            }
            if parent[id] != common {
                parent[id] = common;
                changed = true;
            }
        }
        if !changed {
            return Ok(parent);
        }
    }
}

fn function(plan: &Checked<'_>, module: &Module<'_>, f: &Function<'_>) -> Result<(), String> {
    let parents = dominators(&f.blocks)?;
    let mut defs = vec![None; f.registers.len()];
    for (id, b) in f.blocks.iter().enumerate() {
        let mut define = |r: Reg, pos: usize| -> Result<(), String> {
            let def = defs.get_mut(r).ok_or("invalid register")?;
            if def.replace((id, pos)).is_some() {
                return Err("duplicate register".into());
            }
            Ok(())
        };
        if let Some(r) = b.parameter {
            define(r, 0)?;
        }
        for (pos, i) in b.instructions.iter().enumerate() {
            if let Instruction::Let(r, _) = i {
                define(*r, pos + 1)?;
            }
        }
    }
    if defs.contains(&None) {
        return Err("undefined register".into());
    }
    let slot = |place: &Place| {
        plan.scopes
            .get(place.scope)
            .and_then(|s| s.slots.get(place.slot))
            .copied()
            .ok_or("invalid lexical slot")
    };
    for (id, b) in f.blocks.iter().enumerate() {
        let read = |r: Reg, pos: usize| -> Result<Ty, String> {
            let &(owner, at) = defs
                .get(r)
                .and_then(Option::as_ref)
                .ok_or("invalid register use")?;
            if owner == id {
                if at >= pos {
                    return Err("use before definition".into());
                }
            } else {
                let mut ancestor = id;
                while ancestor != owner {
                    if ancestor == 0 {
                        return Err("definition does not dominate use".into());
                    }
                    ancestor = parents[ancestor];
                }
            }
            Ok(f.registers[r])
        };
        for (pos, i) in b.instructions.iter().enumerate() {
            let get = |r: &Reg| read(*r, pos + 1);
            match i {
                Instruction::Release(p) => {
                    if !slot(p)?.needs_drop() {
                        return Err("invalid release".into());
                    }
                }
                Instruction::Discard(r) => {
                    if !get(r)?.needs_drop() {
                        return Err("invalid discard".into());
                    }
                }
                Instruction::Store(place, r) => {
                    if !plan.accepts(slot(place)?, get(r)?) {
                        return Err("invalid store".into());
                    }
                }
                Instruction::Show(args, _) => {
                    for arg in args {
                        get(arg)?;
                    }
                }
                Instruction::Let(r, op) => {
                    let expected = match op {
                        Op::Native(package, name) => {
                            let def = f
                                .definition
                                .map(|i| plan.definitions[i])
                                .ok_or("native operation in entry")?;
                            if def.native != Some(*package)
                                || def.name.rsplit("::").next() != Some(*name)
                            {
                                return Err("native target mismatch".into());
                            }
                            f.result
                        }
                        Op::Pack(tag, src) => {
                            let ty = f.registers[*r];
                            let Ty::Sum(id, _) = ty else {
                                return Err("expected sum result".into());
                            };
                            let payload = *plan.sums[id as usize]
                                .cases
                                .get(*tag as usize)
                                .ok_or("unknown case")?;
                            if !plan.accepts(
                                payload,
                                src.as_ref().map(get).transpose()?.unwrap_or(Ty::Nil),
                            ) {
                                return Err("variant payload mismatch".into());
                            }
                            ty
                        }
                        Op::IsCase(src, tag) | Op::Unpack(src, tag) => {
                            let Ty::Sum(id, _) = get(src)? else {
                                return Err("expected sum source".into());
                            };
                            let payload = *plan.sums[id as usize]
                                .cases
                                .get(*tag as usize)
                                .ok_or("unknown case")?;
                            if matches!(op, Op::IsCase(..)) {
                                Ty::Bool
                            } else {
                                payload
                            }
                        }
                        Op::Construct(id, args) => {
                            let def = plan.records.get(*id as usize).ok_or("unknown struct")?;
                            if def.fields.len() != args.len() {
                                return Err("wrong constructor arity".into());
                            }
                            for ((_, t), r) in def.fields.iter().zip(args) {
                                if Ty::from(*t) != get(r)? {
                                    return Err("field type mismatch".into());
                                }
                            }
                            Ty::from(def.construction(*id))
                        }
                        Op::Field(p, i, _) | Op::Update(p, i, _, _) => {
                            let (Ty::Record(id, _) | Ty::Object(id)) = slot(p)? else {
                                return Err("expected struct".into());
                            };
                            let ty = Ty::from(
                                plan.records[id as usize]
                                    .fields
                                    .get(*i)
                                    .ok_or("unknown field")?
                                    .1,
                            );
                            if let Op::Update(_, _, value, _) = op {
                                if get(value)? != ty {
                                    return Err("field type mismatch".into());
                                }
                                Ty::Nil
                            } else {
                                ty
                            }
                        }
                        Op::Fixed(n) => Ty::Fixed(n.kind()),
                        Op::Cast(k, r) => {
                            if !get(r)?.number() || k.width().is_none() {
                                return Err("invalid cast".into());
                            }
                            Ty::numeric(*k)
                        }
                        Op::Constant(lit) => match lit {
                            ExprKind::Variant(id, _) => Ty::Enum(*id),
                            ExprKind::Integer(_) => Ty::Int,
                            ExprKind::Float(_) => Ty::Float,
                            ExprKind::Boolean(_) => Ty::Bool,
                            ExprKind::Char(_) => Ty::Char,
                            ExprKind::StringLit(_) => Ty::Str,
                            ExprKind::Nil => Ty::Nil,
                            _ => return Err("invalid constant".into()),
                        },
                        Op::Closure(def) => {
                            plan.definitions.get(*def).ok_or("unknown function")?;
                            Ty::Function(*def)
                        }
                        Op::Load(p) if !slot(p)?.collection() => slot(p)?,
                        Op::Take(p, _) if slot(p)?.owned() => slot(p)?,
                        Op::Access(p)
                            if slot(p)?.collection()
                                || matches!(slot(p)?, Ty::Record(..) | Ty::Object(_)) =>
                        {
                            slot(p)?
                        }
                        Op::Load(_) | Op::Take(..) | Op::Access(_) => {
                            return Err("invalid slot access".into())
                        }
                        Op::Builtin(op, args, field, _) => {
                            let mut types = args.iter().map(get).collect::<Result<Vec<_>, _>>()?;
                            if let Some(i) = field {
                                let Some(Ty::Record(id, true) | Ty::Object(id)) = types.first()
                                else {
                                    return Err("expected an owning struct".into());
                                };
                                types[0] = Ty::from(
                                    plan.records[*id as usize]
                                        .fields
                                        .get(*i)
                                        .ok_or("unknown field")?
                                        .1,
                                );
                            }
                            let empty = match f.registers[*r] {
                                Ty::Array(k) => Some(k),
                                _ => None,
                            };
                            builtin_type(*op, &types, empty)
                                .ok_or("invalid collection operation")?
                        }
                        Op::Unary(op, arg) => match (op, get(arg)?) {
                            (UnOp::Not, Ty::Bool) => Ty::Bool,
                            (UnOp::Neg, t) if t.can_negate() => t,
                            _ => return Err("invalid unary operand".into()),
                        },
                        Op::Binary(op, a, b) => {
                            if matches!(op, BinOp::LogicalAnd | BinOp::LogicalOr) {
                                return Err("eager logical operation".into());
                            }
                            plan.binary(op, get(a)?, get(b)?)
                                .ok_or("invalid binary operands")?
                        }
                        Op::Virtual(base, name, args) => {
                            let spec = crate::ast::RecordDef::method(plan.records, *base, name)
                                .filter(|s| s.dynamic)
                                .ok_or("missing virtual method")?;
                            if args.len() != spec.params.len() + 1
                                || get(&args[0])? != Ty::Object(*base)
                            {
                                return Err("invalid dispatch arguments".into());
                            }
                            for (arg, param) in args[1..].iter().zip(&spec.params) {
                                if !plan.accepts(
                                    Ty::from(param.ok_or("untyped virtual parameter")?),
                                    get(arg)?,
                                ) {
                                    return Err("dispatch type mismatch".into());
                                }
                            }
                            Ty::from(spec.result.ok_or("untyped virtual result")?)
                        }
                        Op::Call {
                            spawn,
                            target,
                            callee,
                            args,
                        } => {
                            let to = module.get(target).ok_or("unknown call target")?;
                            if get(callee)? != Ty::Function(to.definition.ok_or("call to entry")?)
                                || args.len() != to.parameters.len()
                            {
                                return Err("call signature mismatch".into());
                            }
                            for (arg, ty) in args.iter().zip(&to.parameters) {
                                if !plan.accepts(*ty, get(arg)?) {
                                    return Err("call argument mismatch".into());
                                }
                            }
                            if spawn.is_some() {
                                to.result.spawned().ok_or("invalid task result")?
                            } else {
                                to.result
                            }
                        }
                    };
                    if f.registers[*r] != expected {
                        return Err("operation result mismatch".into());
                    }
                }
            }
        }
        let at_end = |r| read(r, b.instructions.len() + 1);
        let end = b.end.as_ref().ok_or("missing terminator")?;
        match end {
            End::Return(r)
                if !plan.accepts(f.result, r.map(at_end).transpose()?.unwrap_or(Ty::Nil)) =>
            {
                return Err("return mismatch".into())
            }
            End::Branch(r, _, _) if at_end(*r)? != Ty::Bool => {
                return Err("non-boolean branch".into())
            }
            _ => {}
        }
        for e in edges(end) {
            let expected = f.blocks[e.target].parameter.map(|r| f.registers[r]);
            if e.argument.map(at_end).transpose()? != expected {
                return Err("block argument mismatch".into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::check;
    use crate::{lexer::Lexer, parser::Parser, resolver::resolve};

    fn invalid(source: &str, edit: impl FnOnce(&mut Function<'_>), expected: &str) {
        let program = resolve(Parser::new(Lexer::new(source)).parse_program().unwrap()).unwrap();
        let plan = check(&program).unwrap();
        let mut ir = compile(&plan).unwrap();
        edit(ir.get_mut(&0).unwrap());
        let err = module(&plan, &ir).unwrap_err();
        assert!(err.contains(expected), "{err}");
    }

    #[test]
    fn rejects_missing_or_invalid_edges() {
        invalid(
            "if(true){}",
            |f| f.blocks[0].end = None,
            "missing terminator",
        );
        invalid(
            "if(true){}",
            |f| f.blocks[0].end = Some(End::Jump(Edge::to(99))),
            "invalid edge",
        );
        invalid(
            "show(false or true)",
            |f| {
                let Some(End::Branch(_, yes, _)) = &mut f.blocks[0].end else {
                    panic!()
                };
                yes.argument = None;
            },
            "block argument mismatch",
        );
        invalid(
            "show(1,true and false)",
            |f| {
                let Some(End::Branch(_, _, no)) = &mut f.blocks[0].end else {
                    panic!()
                };
                no.argument = Some(0);
            },
            "block argument mismatch",
        );
    }

    #[test]
    fn rejects_invalid_registers_and_types() {
        invalid(
            "show(1)",
            |f| f.registers[0] = Ty::Bool,
            "operation result mismatch",
        );
        invalid(
            "show(1)",
            |f| f.blocks[0].instructions.reverse(),
            "use before definition",
        );
        invalid(
            "show(true or false)",
            |f| {
                // The right operand is only defined on one predecessor.
                let join = &mut f.blocks[2];
                join.instructions[0] = Instruction::Show(vec![1], Span { start: 0, end: 0 });
            },
            "does not dominate",
        );
        invalid(
            "make n=1 show(false)",
            |f| {
                f.blocks[0]
                    .instructions
                    .push(Instruction::Store(Place { scope: 0, slot: 0 }, 1));
            },
            "invalid store",
        );
        invalid(
            "func id(n){return n} show(id(1))",
            |f| {
                for inst in &mut f.blocks[0].instructions {
                    if let Instruction::Let(_, Op::Call { args, .. }) = inst {
                        args.clear();
                    }
                }
            },
            "call signature mismatch",
        );
    }
}
