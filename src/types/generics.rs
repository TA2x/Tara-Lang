//! Type parameters are local to the signature and body. Every parameter
//! occurs in an input, so the existing concrete argument key is sufficient.
use super::*;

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
    pub(super) fn generic_call(
        &mut self,
        ctx: Context,
        id: usize,
        args: &[Expr],
        span: Span,
    ) -> Result<Ty, Diagnostic> {
        let def = self.definitions[id];
        let mut bindings = vec![Ty::Unknown; def.generics.len()];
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
                    .map(|t| resolve(t, &bindings, arg.span))
                    .transpose()?;
                let actual = self.contextual(ctx, arg, hint)?;
                if actual.view() {
                    return Err(Diagnostic::new("E4101",arg.span,"cannot pass a view across a function boundary. Use clone for an owned copy"));
                }
                let mut ty = actual;
                if let Some(index) = param.annotation.and_then(TypeAnnotation::parameter) {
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
                    if *bound == Ty::Unknown {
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
                .map(|t| resolve(t, &bindings, span))
                .unwrap_or(Ok(Ty::Unknown));
        }
        self.instantiate(id, types, bindings, span, Some(ctx.function))
    }
}
