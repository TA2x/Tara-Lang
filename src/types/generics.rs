//! Type parameters are local to the signature and body. Every parameter
//! occurs in an input, so the existing concrete argument key is sufficient.
use super::*;
use crate::ast::{Constraint, TypeParameter};

pub(super) fn resolve(ty: TypeAnnotation, bindings: &[Ty], span: Span) -> Result<Ty, Diagnostic> {
    match ty {
        TypeAnnotation::Param(i) => Ok(bindings[i as usize]),
        TypeAnnotation::ArrayParam(i) => match bindings[i as usize] {
            Ty::Unknown => Ok(Ty::Unknown),
            elem => elem.element_kind().map(Ty::Array).ok_or_else(|| {
                Diagnostic::new(
                    "E4501",
                    span,
                    format!("cannot store {elem} in a packed array"),
                )
            }),
        },
        _ => Ok(ty.into()),
    }
}

impl Checked<'_> {
    fn check_bounds(
        &self,
        param: &TypeParameter,
        actual: Ty,
        span: Span,
    ) -> Result<(), Diagnostic> {
        if actual == Ty::Unknown {
            return Ok(());
        }
        for &bound in &param.bounds {
            let (valid, name) = match bound {
                Constraint::Number => (actual.number(), "Number"),
                Constraint::Integer => (
                    actual.number() && !matches!(actual, Ty::Float | Ty::Fixed(Kind::F32)),
                    "Integer",
                ),
                Constraint::Object(id) => (
                    self.accepts(Ty::Object(id), actual),
                    self.records[id as usize].name.as_ref(),
                ),
            };
            if !valid {
                let got = match actual {
                    Ty::Object(id) | Ty::Record(id, _) => {
                        self.records[id as usize].name.to_string()
                    }
                    _ => actual.to_string(),
                };
                return Err(Diagnostic::new(
                    "E4502",
                    span,
                    format!("{} requires {name}, got {got}", param.name),
                )
                .related(param.span));
            }
        }
        Ok(())
    }

    pub(super) fn generic_call(
        &mut self,
        ctx: Context,
        id: usize,
        args: &[Expr],
        type_args: &[TypeAnnotation],
        span: Span,
    ) -> Result<Ty, Diagnostic> {
        let def = self.definitions[id];
        // Stack scratch storage keeps a cache hit free of extra type-binding allocations.
        let mut scratch = [Ty::Unknown; crate::ast::MAX_TYPE_PARAMS];
        let bindings = &mut scratch[..def.generics.len()];
        for (i, &annotation) in type_args.iter().enumerate() {
            let ty = self.annotation(annotation, None, span)?;
            self.check_bounds(&def.generics[i], ty, span)?;
            bindings[i] = ty;
        }
        let offset = def.params.len() - args.len();
        let mut types = vec![Ty::Unknown; def.params.len()];
        if offset != 0 {
            types[0] = def.params[0].annotation.unwrap().into();
        }
        // Resolve expressions before bare numbers so either argument can
        // supply a width. IR always evaluates the arguments left to right.
        for literals in [false, true] {
            for (i, arg) in args.iter().enumerate() {
                if is_literal(arg) != literals {
                    continue;
                }
                let param = &def.params[i + offset];
                let hint = param
                    .annotation
                    .map(|t| self.annotation(t, Some(bindings), arg.span))
                    .transpose()?;
                let actual = self.contextual(ctx, arg, hint)?;
                if actual.view() {
                    return Err(Diagnostic::new("E4101",arg.span,"cannot pass a view across a function boundary. Use clone for an owned copy"));
                }
                let mut ty = actual;
                if let Some(TypeAnnotation::Template(template)) = param.annotation {
                    if actual != Ty::Unknown {
                        let defn = &self.enums[template as usize];
                        let Ty::Sum(id, _) = actual else {
                            return Err(Diagnostic::new(
                                "E4501",
                                arg.span,
                                "expected Option or Result",
                            ));
                        };
                        let sum = &self.sums[id as usize];
                        if sum.family != defn.family {
                            return Err(Diagnostic::new(
                                "E4501",
                                arg.span,
                                "different enum family",
                            ));
                        }
                        for (&part, &actual) in defn.payloads.iter().zip(&sum.cases) {
                            if let Some(index) = part.parameter() {
                                let t = &def.generics[index];
                                let inferred = if matches!(part, TypeAnnotation::ArrayParam(_)) {
                                    let Ty::Array(k) = actual else {
                                        return Err(Diagnostic::new(
                                            "E4501",
                                            arg.span,
                                            "expected array payload",
                                        ));
                                    };
                                    Ty::element(k)
                                } else {
                                    actual
                                };
                                if inferred == Ty::Nil {
                                    return Err(Diagnostic::new(
                                        "E4501",
                                        arg.span,
                                        "cannot infer a type from void",
                                    ));
                                }
                                if bindings[index] == Ty::Unknown {
                                    self.check_bounds(t, inferred, arg.span)?;
                                    bindings[index] = inferred;
                                }
                            }
                            self.require(
                                resolve(part, bindings, arg.span)?,
                                actual,
                                arg.span,
                                "payload",
                            )?;
                        }
                        let expected = self.annotation(
                            TypeAnnotation::Template(template),
                            Some(bindings),
                            arg.span,
                        )?;
                        self.require(expected, actual, arg.span, &param.name)?;
                    }
                } else if let Some(index) = param.annotation.and_then(TypeAnnotation::parameter) {
                    let t = &def.generics[index];
                    let inferred = match (param.annotation, actual) {
                        (_, Ty::Unknown) => Ty::Unknown,
                        (Some(TypeAnnotation::ArrayParam(_)), Ty::Array(k)) => Ty::element(k),
                        (Some(TypeAnnotation::ArrayParam(_)), _) => {
                            return Err(Diagnostic::new(
                                "E4501",
                                arg.span,
                                format!("expected Array<{}>, got {actual}", t.name),
                            )
                            .related(t.span))
                        }
                        _ => actual,
                    };
                    let bound = &mut bindings[index];
                    if !type_args.is_empty() {
                        // Explicitly naming a base or trait requests a shared
                        // specialization. An inferred T keeps its exact type.
                        let expected = hint.unwrap();
                        self.require(expected, actual, arg.span, &t.name)
                            .map_err(|e| e.related(t.span))?;
                        ty = expected;
                    } else if *bound == Ty::Unknown {
                        self.check_bounds(t, inferred, arg.span)?;
                        *bound = inferred;
                    } else if inferred != Ty::Unknown && *bound != inferred {
                        return Err(Diagnostic::new(
                            "E4501",
                            arg.span,
                            format!("'{}' binds {} to {bound}, got {inferred}", def.name, t.name),
                        )
                        .related(t.span));
                    }
                } else if let Some(expected) = hint {
                    self.require(expected, actual, arg.span, &param.name)
                        .map_err(|e| e.related(param.span))?;
                    ty = expected;
                }
                types[i + offset] = ty;
            }
        }
        // Calls within an unspecialized definition can still have unknown
        // inputs. Avoid generating partially specialized functions.
        if types.contains(&Ty::Unknown) {
            return def
                .result
                .map(|t| self.annotation(t, Some(bindings), span))
                .unwrap_or(Ok(Ty::Unknown));
        }
        self.instantiate(id, types, bindings, span, Some(ctx.function))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{lexer::Lexer, parser::Parser, resolver::resolve};

    #[test]
    fn work_budget_counts_each_body_once_per_distinct_signature() {
        let source = "func id<T>(x:T):T{return x} id(1) id(2) id<int>(3) id(true)";
        let program = resolve(Parser::new(Lexer::new(source)).parse_program().unwrap()).unwrap();
        // Return and identifier, once each for the definition, int and bool.
        let plan = check_with_budget(&program, 6).unwrap();
        assert_eq!(plan.instances.len(), 3);
        assert_eq!(plan.remaining_work, 0);
        let error = check_with_budget(&program, 5).err().unwrap();
        assert_eq!(error.code, "E4005");
        assert!(error.message.contains("specialization work"));
    }
}
