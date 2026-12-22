//! Intern concrete Option and Result layouts alongside named payload enums.
//! Variant zero is the success path for both built-in families.
use super::*;
use crate::ast::Family;

impl Checked<'_> {
    pub(super) fn is_result(&self, ty: Ty) -> bool {
        matches!(ty, Ty::Sum(id, _) if self.sums[id as usize].family == Family::Result)
    }

    // Expand source-level names only when reporting an error.
    pub(super) fn describe(&self, ty: Ty) -> String {
        match ty {
            Ty::Sum(id, _) => {
                let sum = &self.sums[id as usize];
                if let Family::Named(index) = sum.family {
                    return self.enums[index as usize].name.to_string();
                }
                let success = if sum.cases[0] == Ty::Nil {
                    "void".into()
                } else {
                    self.describe(sum.cases[0])
                };
                match sum.family {
                    Family::Option => format!("Option<{success}>"),
                    _ if sum.cases[1] == Ty::Str => format!("Result<{success}>"),
                    _ => format!("Result<{success}, {}>", self.describe(sum.cases[1])),
                }
            }
            Ty::Enum(id) => self.enums[id as usize].name.to_string(),
            Ty::Record(id, _) | Ty::Object(id) => self.records[id as usize].name.to_string(),
            _ => ty.to_string(),
        }
    }

    pub(super) fn propagation(
        &self,
        source: Ty,
        result: Option<Ty>,
        span: Span,
        is_try: bool,
    ) -> Result<Ty, Diagnostic> {
        if is_try && source != Ty::Unknown && !self.is_result(source) {
            return Err(Diagnostic::new(
                "E4602",
                span,
                "try needs a Result value or a call to a function declared with throws",
            ));
        }
        let input = match source {
            Ty::Sum(id, _) if !matches!(self.sums[id as usize].family, Family::Named(_)) => {
                &self.sums[id as usize]
            }
            Ty::Unknown => return Ok(Ty::Unknown),
            _ => {
                return Err(Diagnostic::new(
                    "E4602",
                    span,
                    "? needs an Option or Result value",
                ))
            }
        };
        match result {
            Some(Ty::Unknown) => {}
            Some(Ty::Sum(id, _)) => {
                let target = &self.sums[id as usize];
                if input.family != target.family || input.cases[1] != target.cases[1] {
                    return Err(Diagnostic::new(
                        "E4602",
                        span,
                        if is_try {
                            "the caller must declare the same error type or handle it with catch"
                        } else {
                            "? requires the same Option or Result family and the same error type"
                        },
                    ));
                }
            }
            _ => {
                return Err(Diagnostic::new(
                    "E4602",
                    span,
                    if is_try {
                        "handle the error with catch or declare throws on the calling function"
                    } else {
                        "declare an Option or Result return type to use ?"
                    },
                ))
            }
        }
        Ok(input.cases[0])
    }

    fn intern_sum(&mut self, family: Family, cases: [Ty; 2], span: Span) -> Result<Ty, Diagnostic> {
        if cases.contains(&Ty::Unknown) {
            return Ok(Ty::Unknown);
        }
        if cases
            .iter()
            .any(|t| t.view() || matches!(t, Ty::Task(_) | Ty::Function(_) | Ty::Sum(..)))
        {
            return Err(Diagnostic::new(
                "E4600",
                span,
                "expected a non-nested payload, not a view or function",
            ));
        }
        if let Some((id, sum)) = self
            .sums
            .iter()
            .enumerate()
            .find(|(_, s)| s.family == family && s.cases == cases)
        {
            return Ok(sum.ty(id as u16));
        }
        if self.sums.len() >= 4096 {
            return Err(Diagnostic::new(
                "E4005",
                span,
                "enum specialization limit exceeded",
            ));
        }
        let id = self.sums.len() as u16;
        let sum = Sum {
            family,
            cases: cases.to_vec(),
        };
        let ty = sum.ty(id);
        self.sums.push(sum);
        Ok(ty)
    }

    pub(super) fn annotation(
        &mut self,
        ty: TypeAnnotation,
        bindings: Option<&[Ty]>,
        span: Span,
    ) -> Result<Ty, Diagnostic> {
        let bindings = bindings.unwrap_or(&self.active_types);
        let TypeAnnotation::Template(id) = ty else {
            return generics::resolve(ty, bindings, span);
        };
        let def = &self.enums[id as usize];
        let success = generics::resolve(def.payloads[0], bindings, span)?;
        let error = generics::resolve(def.payloads[1], bindings, span)?;
        if (success == Ty::Nil && def.payloads[0] != TypeAnnotation::Void)
            || (def.family == Family::Result && error == Ty::Nil)
        {
            return Err(Diagnostic::new(
                "E4600",
                span,
                "a type parameter cannot supply an empty payload",
            ));
        }
        self.intern_sum(def.family, [success, error], span)
    }

    pub(super) fn case_type(
        &mut self,
        ctx: Context,
        family: Family,
        tag: u16,
        value: Option<&Expr>,
        hint: Option<Ty>,
        span: Span,
    ) -> Result<Ty, Diagnostic> {
        let id = match (family, hint) {
            (Family::Named(id), _) => id,
            (_, Some(Ty::Sum(id, _))) if self.sums[id as usize].family == family => id,
            // A preceding Some(callback(...)) may depend on an inferred
            // parameter. Defer its None arm until this instance is concrete.
            (_, Some(Ty::Unknown))
                if self.active_types.contains(&Ty::Unknown)
                    || (family == Family::Option
                        && tag == 1
                        && self.results[ctx.function] == Some(Ty::Unknown)) =>
            {
                if let Some(v) = value {
                    self.expr(ctx, v)?;
                }
                return Ok(Ty::Unknown);
            }
            (_, _) if tag == 0 => {
                let success = if let Some(v) = value {
                    let ty = self.expr(ctx, v)?;
                    if ty == Ty::Nil {
                        return Err(Diagnostic::new(
                            "E4600",
                            span,
                            "use None or Ok() for an empty case",
                        ));
                    }
                    ty
                } else {
                    Ty::Nil
                };
                let error = if family == Family::Result {
                    Ty::Str
                } else {
                    Ty::Nil
                };
                return self.intern_sum(family, [success, error], span);
            }
            _ => {
                return Err(Diagnostic::new(
                    "E4601",
                    span,
                    "add an Option<T> or Result<T, E> annotation to specify the success type",
                ))
            }
        };
        let sum = &self.sums[id as usize];
        let ty = sum.ty(id);
        let expected = sum.cases[tag as usize];
        if (expected == Ty::Nil) == value.is_some() {
            return Err(Diagnostic::new(
                "E4600",
                span,
                "payload does not match this variant",
            ));
        }
        if let Some(v) = value {
            let actual = self.contextual(ctx, v, Some(expected))?;
            let context = match (family, tag) {
                (Family::Result, 0) => "success value",
                (Family::Result, 1) => "error value",
                _ => "variant payload",
            };
            self.require(expected, actual, v.span, context)?;
        }
        Ok(ty)
    }
}
