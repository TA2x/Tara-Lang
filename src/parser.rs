use crate::ast::{BinOp, Expr, ExprKind, Parameter, Program, Stmt, StmtKind, TypeAnnotation, UnOp};
use crate::ast::{Constraint, Family, RecordDef, Reference, TypeParameter, MAX_TYPE_PARAMS};
use crate::diagnostic::Diagnostic;
use crate::lexer::Lexer;
use crate::token::{Token, TokenKind};
use std::rc::Rc;

mod iteration;
mod lambdas;
mod modules;
mod results;
pub use modules::literal;
use results::Returns;

pub struct Parser<'src> {
    module: modules::Namespace,
    lexer: Lexer<'src>,
    current: Token,
    enums: Vec<crate::ast::EnumDef>,
    records: Vec<RecordDef>,
    // Count inherited initializer source once per expansion. Bound fan-out
    // before cloning the template, independently of the nesting limit.
    init_sizes: Vec<usize>,
    expansion_budget: usize,
    generics: Vec<TypeParameter>,
    lambdas: Vec<Stmt>,
    returns: Option<Returns>,
    depth: usize,
}

impl<'src> Parser<'src> {
    pub fn new(mut lexer: Lexer<'src>) -> Self {
        Self {
            module: Default::default(),
            current: lexer.next_token(),
            lexer,
            enums: vec![],
            records: vec![],
            init_sizes: vec![],
            expansion_budget: 4 * 1024 * 1024,
            generics: vec![],
            lambdas: vec![],
            returns: None,
            depth: 0,
        }
    }

    fn enumeration(&self, name: &str) -> Option<u16> {
        let name = self.module.type_name(name);
        self.enums
            .iter()
            .position(|e| &*e.name == name)
            .map(|i| i as u16)
    }

    fn parse_enum(&mut self) -> Result<(), Diagnostic> {
        self.advance();
        let name = self.expect_ident()?;
        if matches!(
            &*name,
            "Array" | "Weak" | "Option" | "Result" | "Some" | "None" | "Ok" | "Err"
        ) || self.record(&name).is_some()
            || self.enumeration(&name).is_some()
            || self.enums.len() >= 4096
        {
            return Err(self.error(format!("duplicate, reserved or excess enum '{name}'")));
        }
        self.expect(TokenKind::LeftBrace)?;
        let name = self.module.define_type(name, self.current.span)?;
        let mut variants = Vec::new();
        let mut payloads = Vec::new();
        while !self.check(&TokenKind::RightBrace) {
            let span = self.current.span;
            let variant = self.expect_ident()?;
            if variants.contains(&variant) || variants.len() >= 1024 {
                return Err(Diagnostic::new(
                    "E4203",
                    span,
                    format!("duplicate or excess variant '{variant}'"),
                ));
            }
            let payload = if self.check(&TokenKind::LeftParen) {
                self.advance();
                let ty = self.parse_type_annotation()?;
                if matches!(ty, TypeAnnotation::Void | TypeAnnotation::Sum(..)) {
                    return Err(self.error("expected one non-nested payload type"));
                }
                self.expect(TokenKind::RightParen)?;
                ty
            } else {
                TypeAnnotation::Void
            };
            payloads.push(payload);
            variants.push(variant);
            if matches!(self.peek_kind(), TokenKind::Comma | TokenKind::Semicolon) {
                self.advance();
            }
        }
        if variants.is_empty() {
            return Err(self.error("an enum needs at least one variant"));
        }
        self.advance();
        if payloads.iter().all(|t| *t == TypeAnnotation::Void) {
            payloads = vec![];
        }
        self.enums.push(crate::ast::EnumDef {
            family: Family::Named(self.enums.len() as u16),
            name,
            variants,
            payloads,
        });
        Ok(())
    }

    fn record(&self, name: &str) -> Option<u16> {
        let name = self.module.type_name(name);
        self.records
            .iter()
            .position(|r| &*r.name == name)
            .map(|i| i as u16)
    }

    fn parse_record(&mut self, declarations: &mut Vec<Stmt>) -> Result<(), Diagnostic> {
        let abstract_type = self.check(&TokenKind::Abstract);
        if abstract_type {
            self.advance();
            if !self.check(&TokenKind::Class) {
                return Err(self.error("expected class after abstract"));
            }
        }
        let is_trait = self.check(&TokenKind::Trait);
        let abstract_type = abstract_type || is_trait;
        let class = is_trait || self.check(&TokenKind::Class);
        let mut private = std::collections::HashSet::new();
        self.advance();
        let name = self.expect_ident()?;
        if matches!(
            &*name,
            "Array" | "Weak" | "Option" | "Result" | "Some" | "None" | "Ok" | "Err"
        ) || self.record(&name).is_some()
            || self.enumeration(&name).is_some()
            || self.records.len() >= 4096
        {
            return Err(self.error(format!("duplicate, reserved or excess struct '{name}'")));
        }
        let name = self.module.define_type(name, self.current.span)?;
        let mut base = None;
        let mut supers = Vec::new();
        if class && !is_trait && self.check(&TokenKind::Colon) {
            self.advance();
            loop {
                let parent = self.type_ident()?;
                let id = self
                    .record(&parent)
                    .filter(|&i| self.records[i as usize].class)
                    .ok_or_else(|| {
                        self.error(format!(
                            "expected a previously declared class or trait, got '{parent}'"
                        ))
                    })?;
                let def = &self.records[id as usize];
                if !def.is_trait {
                    if !supers.is_empty() {
                        return Err(self.error("list one base class before any traits"));
                    }
                    base = Some(id);
                    supers.extend_from_slice(&def.supers);
                }
                if supers.contains(&id) {
                    return Err(self.error("duplicate or already inherited trait"));
                }
                supers.push(id);
                if supers.len() > 32 {
                    return Err(self.error("supertype limit exceeded"));
                }
                if !self.check(&TokenKind::Comma) {
                    break;
                }
                self.advance();
            }
            supers.sort_unstable();
        }
        let mut fields = vec![];
        let mut unique = false;
        if let Some(id) = base {
            let parent = &self.records[id as usize];
            fields.clone_from(&parent.fields);
            unique = parent.unique;
        }
        self.expect(TokenKind::LeftBrace)?;
        let mut visibility = None;
        loop {
            if is_trait {
                break;
            }
            if class && matches!(self.peek_kind(), TokenKind::Public | TokenKind::Private) {
                visibility = Some(self.check(&TokenKind::Public));
                self.advance();
            }
            if matches!(
                self.peek_kind(),
                TokenKind::RightBrace
                    | TokenKind::Func
                    | TokenKind::Public
                    | TokenKind::Virtual
                    | TokenKind::Override
                    | TokenKind::Abstract
            ) || (class && matches!(self.peek_kind(), TokenKind::Identifier(n) if &**n=="init"))
            {
                break;
            }
            let span = self.current.span;
            let field = self.expect_ident()?;
            if class && !visibility.take().unwrap_or(false) {
                private.insert(field.clone());
            }
            if supers
                .iter()
                .any(|&i| self.records[i as usize].methods.contains_key(&field))
            {
                return Err(self.error("field conflicts with inherited method"));
            }
            if &*field == "self" || fields.len() >= 1024 || fields.iter().any(|(n, _)| n == &field)
            {
                return Err(Diagnostic::new(
                    "E2002",
                    span,
                    format!("duplicate or excess field '{field}'"),
                ));
            }
            self.expect(TokenKind::Colon)?;
            let ty = self.parse_type_annotation()?;
            match ty {
                TypeAnnotation::Sum(..)
                | TypeAnnotation::Object(_)
                | TypeAnnotation::Record(..)
                | TypeAnnotation::Void => {
                    return Err(Diagnostic::new(
                        "E4200",
                        span,
                        "expected a scalar, Array or Text field",
                    ))
                }
                TypeAnnotation::Text | TypeAnnotation::Array(_) => unique = true,
                _ => {}
            }
            fields.push((field, ty));
            if matches!(self.peek_kind(), TokenKind::Comma | TokenKind::Semicolon) {
                self.advance();
            }
        }
        let id = self.records.len() as u16;
        self.init_sizes.push(0);
        self.records.push(RecordDef {
            name: name.clone(),
            fields,
            unique,
            class,
            abstract_type,
            is_trait,
            base,
            supers,
            methods: Default::default(),
            constructor: (class && !is_trait).then_some(declarations.len()),
            private,
        });
        let annotation = self.records[id as usize].annotation(id);
        if class && !is_trait {
            let explicit = matches!(self.peek_kind(),TokenKind::Identifier(n) if &**n=="init");
            if explicit && visibility == Some(false) {
                return Err(self.error("init must be accessible"));
            }
            if !explicit
                && self.records[id as usize].fields.len()
                    != base.map_or(0, |b| self.records[b as usize].fields.len())
            {
                return Err(self.error("expected init(...) after class fields"));
            }
            declarations.push(self.constructor(id, declarations, explicit)?);
            if explicit {
                visibility = None;
            }
        }
        // Methods use the ordinary function pipeline. The receiver is a
        // hidden first parameter, and the internal name cannot be shadowed.
        while !self.check(&TokenKind::RightBrace) {
            let span = self.current.span;
            let access = if visibility.is_some() {
                visibility.take()
            } else if self.check(&TokenKind::Public) || (class && self.check(&TokenKind::Private)) {
                Some(self.advance().kind == TokenKind::Public)
            } else {
                None
            };
            let mut required = class && self.check(&TokenKind::Abstract);
            let overrides = class && self.check(&TokenKind::Override);
            let dynamic = required || overrides || (class && self.check(&TokenKind::Virtual));
            if dynamic {
                self.advance();
            }
            let dynamic = dynamic || is_trait;
            let public = access.unwrap_or(dynamic);
            if dynamic && !public || required && !abstract_type {
                return Err(Diagnostic::new(
                    "E4401",
                    span,
                    "virtual members are public and abstract methods require an abstract class",
                ));
            }
            let mut method = if required || is_trait {
                self.expect(TokenKind::Func)?;
                let name = self.expect_ident()?;
                let (params, return_type, style) = self.signature(None)?;
                let body = if is_trait && !required && self.check(&TokenKind::LeftBrace) {
                    self.function_block(style)?
                } else {
                    required = true;
                    if self.check(&TokenKind::Semicolon) {
                        self.advance();
                    }
                    vec![]
                };
                StmtKind::FuncDef {
                    native: None,
                    generics: Box::default(),
                    public,
                    name,
                    params,
                    return_type,
                    body,
                }
            } else {
                self.parse_func_def(public)?
            };
            let StmtKind::FuncDef {
                name: method_name,
                generics,
                params,
                return_type,
                ..
            } = &mut method
            else {
                unreachable!()
            };
            if self.records[id as usize]
                .fields
                .iter()
                .any(|(n, _)| n == method_name)
            {
                return Err(Diagnostic::new(
                    "E2002",
                    span,
                    "method conflicts with a field",
                ));
            }
            if dynamic && !generics.is_empty() {
                return Err(Diagnostic::new(
                    "E4500",
                    span,
                    "virtual methods require a concrete signature",
                ));
            }
            let spec = crate::ast::Method {
                params: params.iter().map(|p| p.annotation).collect(),
                result: *return_type,
                public,
                dynamic,
                required,
            };
            if dynamic && (spec.result.is_none() || spec.params.iter().any(Option::is_none)) {
                return Err(Diagnostic::new(
                    "E4401",
                    span,
                    "virtual methods need parameter and result types",
                ));
            }
            if let Some(parent) =
                base.and_then(|b| RecordDef::class_method(&self.records, b, method_name))
            {
                if !parent.dynamic || !overrides {
                    return Err(Diagnostic::new(
                        "E4401",
                        span,
                        "only virtual methods can be replaced. Use override func",
                    ));
                }
                if spec.params != parent.params || spec.result != parent.result {
                    return Err(Diagnostic::new(
                        "E4401",
                        span,
                        format!("override of '{method_name}' must match the inherited signature"),
                    ));
                }
            } else if overrides {
                return Err(Diagnostic::new(
                    "E4401",
                    span,
                    format!("no virtual method '{method_name}' to override"),
                ));
            }
            if self.records[id as usize]
                .methods
                .insert(method_name.clone(), spec)
                .is_some()
            {
                return Err(Diagnostic::new(
                    "E2002",
                    span,
                    format!("duplicate method '{method_name}'"),
                ));
            }
            if required {
                continue;
            }
            if class && !public {
                self.records[id as usize]
                    .private
                    .insert(method_name.clone());
            }
            *method_name = format!("{name}.{method_name}").into();
            params.insert(
                0,
                Parameter {
                    span,
                    name: "self".into(),
                    annotation: Some(annotation),
                },
            );
            declarations.push(Stmt::new(span, method));
        }
        self.check_contracts(id)?;
        self.advance();
        Ok(())
    }

    fn check_contracts(&self, id: u16) -> Result<(), Diagnostic> {
        let def = &self.records[id as usize];
        let mut defaults = std::collections::HashSet::new();
        for &ancestor in &def.supers {
            let parent = &self.records[ancestor as usize];
            for (name, spec) in &parent.methods {
                if !spec.required && !parent.is_trait {
                    continue;
                }
                let implementation = RecordDef::method(&self.records, id, name);
                if !def.abstract_type && implementation.is_none_or(|m| m.required) {
                    return Err(Diagnostic::new(
                        "E4402",
                        self.current.span,
                        format!("'{}' must implement '{name}'", def.name),
                    ));
                }
                if parent.is_trait {
                    let compatible = implementation.is_some_and(|m| {
                        m.public && m.params == spec.params && m.result == spec.result
                    });
                    if !compatible || def.fields.iter().any(|(n, _)| n == name) {
                        return Err(Diagnostic::new(
                            "E4403",
                            self.current.span,
                            format!(
                                "'{name}' must match the public signature in '{}'",
                                parent.name
                            ),
                        ));
                    }
                    if !spec.required
                        && !defaults.insert(name)
                        && RecordDef::class_method(&self.records, id, name).is_none()
                    {
                        return Err(Diagnostic::new(
                            "E4403",
                            self.current.span,
                            format!(
                                "conflicting trait defaults for '{name}'. Define a public method"
                            ),
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn parse_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let span = self.current.span;
        if self.word("import") || self.word("from") {
            return Err(Diagnostic::new(
                "E4700",
                span,
                "put imports at the start of the file",
            ));
        }
        let throwing = self.starts_throw();
        let stmt = match self.peek_kind() {
            TokenKind::Make | TokenKind::Const => self.parse_make()?,
            TokenKind::Show => self.parse_show()?,
            TokenKind::Return => self.parse_return()?,
            TokenKind::Identifier(_) if throwing => self.parse_throw()?,
            TokenKind::Match => self.parse_match()?,
            TokenKind::If => self.parse_if()?,
            TokenKind::While => self.parse_while()?,
            TokenKind::For => self.parse_for()?,
            TokenKind::Func => self.parse_func_def(false)?,
            TokenKind::Public => {
                if self.depth != 0 {
                    return Err(self.error("public functions must be declared at file scope"));
                }
                self.advance();
                self.parse_func_def(true)?
            }
            _ => self.parse_expr_stmt()?,
        };

        if self.check(&TokenKind::Semicolon) {
            self.advance();
        }

        Ok(Stmt::new(span, stmt))
    }

    fn parse_make(&mut self) -> Result<StmtKind, Diagnostic> {
        let constant = self.advance().kind == TokenKind::Const;
        let name = self.expect_ident()?;
        let annotation = if self.check(&TokenKind::Colon) {
            self.advance();
            if self.check(&TokenKind::TypeVoid) {
                return Err(self.error("a binding cannot have type void"));
            }
            Some(self.parse_type_annotation()?)
        } else {
            None
        };
        self.expect(TokenKind::Equal)?;
        let init = self.parse_expr()?;
        Ok(StmtKind::Make {
            name,
            init,
            annotation,
            constant,
        })
    }

    fn parse_show(&mut self) -> Result<StmtKind, Diagnostic> {
        self.expect(TokenKind::Show)?;
        self.expect(TokenKind::LeftParen)?;
        let args = self.parse_expr_list(TokenKind::RightParen)?;
        self.expect(TokenKind::RightParen)?;
        Ok(StmtKind::Show { args })
    }

    fn parse_return(&mut self) -> Result<StmtKind, Diagnostic> {
        if self.returns.is_none() {
            return Err(self.error("return outside a function"));
        }
        let span = self.expect(TokenKind::Return)?.span;
        let value = if self.check(&TokenKind::Semicolon)
            || self.check(&TokenKind::RightBrace)
            || self.at_end()
        {
            None
        } else {
            Some(self.parse_expr()?)
        };
        if self.returns != Some(Returns::Ordinary) {
            return self.success(span, value);
        }
        Ok(StmtKind::Return { value })
    }

    fn parse_match(&mut self) -> Result<StmtKind, Diagnostic> {
        self.advance();
        let value = self.parse_expr()?;
        self.expect(TokenKind::LeftBrace)?;
        let mut arms = Vec::new();
        while !self.check(&TokenKind::RightBrace) {
            let span = self.current.span;
            let pattern = if matches!(self.peek_kind(),TokenKind::Identifier(n) if &**n=="_") {
                self.advance();
                None
            } else {
                let p = self.parse_unary()?;
                let valid = match &p.kind {
                    ExprKind::Case(_, _, Some(binding)) => {
                        binding.variable().is_some_and(|v| !v.text.contains("::"))
                    }
                    ExprKind::Case(_, _, None)
                    | ExprKind::Variant(..)
                    | ExprKind::Boolean(_)
                    | ExprKind::Integer(_)
                    | ExprKind::Wide(_)
                    | ExprKind::Char(_)
                    | ExprKind::StringLit(_) => true,
                    ExprKind::UnaryOp {
                        op: UnOp::Neg,
                        operand,
                    } => matches!(operand.kind, ExprKind::Integer(_) | ExprKind::Wide(_)),
                    _ => false,
                };
                if !valid {
                    return Err(Diagnostic::new(
                        "E4204",
                        span,
                        "expected an enum variant, integer, bool, char, string or _",
                    ));
                }
                Some(p)
            };
            self.expect(TokenKind::Arrow)?;
            let body = self.parse_block()?;
            arms.push(crate::ast::MatchArm {
                span,
                pattern,
                body,
            });
            if self.check(&TokenKind::Comma) {
                self.advance();
            }
        }
        if arms.is_empty() {
            return Err(self.error("match needs at least one arm"));
        }
        self.advance();
        Ok(StmtKind::Match { value, arms })
    }

    fn parse_if(&mut self) -> Result<StmtKind, Diagnostic> {
        self.expect(TokenKind::If)?;
        self.expect(TokenKind::LeftParen)?;
        let condition = self.parse_expr()?;
        self.expect(TokenKind::RightParen)?;
        let then_body = self.parse_block()?;
        let else_body = if self.check(&TokenKind::Else) {
            self.advance();
            Some(self.parse_block()?)
        } else {
            None
        };
        Ok(StmtKind::If {
            condition,
            then_body,
            else_body,
        })
    }

    fn parse_while(&mut self) -> Result<StmtKind, Diagnostic> {
        self.expect(TokenKind::While)?;
        self.expect(TokenKind::LeftParen)?;
        let condition = self.parse_expr()?;
        self.expect(TokenKind::RightParen)?;
        let body = self.parse_block()?;
        Ok(StmtKind::While { condition, body })
    }

    fn parse_for(&mut self) -> Result<StmtKind, Diagnostic> {
        self.expect(TokenKind::For)?;
        if matches!(self.peek_kind(), TokenKind::Identifier(_)) {
            return self.for_each();
        }
        self.expect(TokenKind::LeftParen)?;

        let init = if matches!(self.peek_kind(), TokenKind::Make | TokenKind::Const) {
            let span = self.current.span;
            let decl = Stmt::new(span, self.parse_make()?);
            self.expect(TokenKind::Semicolon)?;
            Some(Box::new(decl))
        } else if self.check(&TokenKind::Semicolon) {
            self.advance();
            None
        } else {
            let expr = self.parse_expr()?;
            self.expect(TokenKind::Semicolon)?;
            Some(Box::new(Stmt::new(expr.span, StmtKind::Expression(expr))))
        };

        let condition = if self.check(&TokenKind::Semicolon) {
            None
        } else {
            Some(self.parse_expr()?)
        };
        self.expect(TokenKind::Semicolon)?;

        let update = if self.check(&TokenKind::RightParen) {
            None
        } else {
            Some(Box::new(self.parse_expr()?))
        };
        self.expect(TokenKind::RightParen)?;

        let body = self.parse_block()?;
        Ok(StmtKind::For {
            init,
            condition,
            update,
            body,
        })
    }

    fn parse_func_def(&mut self, public: bool) -> Result<StmtKind, Diagnostic> {
        self.expect(TokenKind::Func)?;

        let legacy_type = if self.peek_is_type() {
            Some(self.parse_type_annotation()?)
        } else {
            None
        };

        let name = self.expect_ident()?;
        self.function_body(public, name, legacy_type)
    }

    fn constructor(
        &mut self,
        id: u16,
        declarations: &[Stmt],
        explicit: bool,
    ) -> Result<Stmt, Diagnostic> {
        let span = if explicit {
            self.advance().span
        } else {
            self.current.span
        };
        let name = format!("{}#init", self.records[id as usize].name).into();
        let mut function = if explicit {
            self.function_body(true, name, None)?
        } else {
            StmtKind::FuncDef {
                native: None,
                generics: Box::default(),
                public: true,
                name,
                params: vec![],
                body: vec![],
                return_type: None,
            }
        };
        let StmtKind::FuncDef {
            params,
            return_type,
            body,
            ..
        } = &mut function
        else {
            unreachable!()
        };
        if return_type.is_some()
            || params
                .iter()
                .any(|p| &*p.name == "self" || p.annotation.is_none())
        {
            return Err(Diagnostic::new(
                "E4300",
                span,
                "init requires typed parameters, no self parameter and no result annotation",
            ));
        }
        let own_size = (self.current.span.start - span.start) as usize
            + self.records[id as usize].fields.len() * 16;
        self.init_sizes[id as usize] = own_size;
        if let Some(base) = self.records[id as usize].base {
            let inherited_size = self.init_sizes[base as usize];
            self.expansion_budget = self
                .expansion_budget
                .checked_sub(inherited_size)
                .ok_or_else(|| self.error("inherited initializer expansion limit exceeded"))?;
            self.init_sizes[id as usize] += inherited_size;
            let parent = &self.records[base as usize];
            let StmtKind::FuncDef {
                params: inputs,
                body: template,
                ..
            } = &declarations[parent.constructor.unwrap()].kind
            else {
                unreachable!()
            };
            let args = if !explicit {
                params.clone_from(inputs);
                inputs
                    .iter()
                    .map(|p| Expr::new(span, ExprKind::Identifier(Reference::from(p.name.clone()))))
                    .collect()
            } else if matches!(body.first().map(|s|&s.kind),Some(StmtKind::Expression(Expr{kind:ExprKind::Call{callee,..},..})) if &*callee.text=="super" && callee.member.is_none())
            {
                let StmtKind::Expression(Expr {
                    kind:
                        ExprKind::Call {
                            args, type_args, ..
                        },
                    ..
                }) = body.remove(0).kind
                else {
                    unreachable!()
                };
                if !type_args.is_empty() {
                    return Err(Diagnostic::new(
                        "E4501",
                        span,
                        "super does not take type arguments",
                    ));
                }
                args
            } else {
                vec![]
            };
            if args.len() != inputs.len() {
                return Err(Diagnostic::new(
                    "E4400",
                    span,
                    format!(
                        "start init with super(...) using {} argument(s)",
                        inputs.len()
                    ),
                ));
            }
            let inherited = template[parent.fields.len()..template.len() - 1].to_vec();
            body.insert(
                0,
                Stmt::new(
                    span,
                    StmtKind::BaseInit {
                        base,
                        params: inputs.clone(),
                        args,
                        body: inherited,
                    },
                ),
            );
        }
        *return_type = Some(self.records[id as usize].construction(id));
        // Build a factory. Only the final Construct instruction publishes
        // an object, so a partially initialized self can never escape.
        let mut slots = Vec::new();
        let mut values = Vec::new();
        for (field, ty) in &self.records[id as usize].fields {
            let name: Rc<str> = format!("#{field}").into();
            slots.push(Stmt::new(
                span,
                StmtKind::FieldSlot {
                    name: name.clone(),
                    ty: *ty,
                },
            ));
            values.push(Expr::new(span, ExprKind::Identifier(Reference::from(name))));
        }
        slots.append(body);
        slots.push(Stmt::new(
            span,
            StmtKind::Return {
                value: Some(Expr::new(span, ExprKind::Construct(id, values))),
            },
        ));
        *body = slots;
        Ok(Stmt::new(span, function))
    }

    fn function_body(
        &mut self,
        public: bool,
        name: Rc<str>,
        legacy_type: Option<TypeAnnotation>,
    ) -> Result<StmtKind, Diagnostic> {
        let outer_types = std::mem::take(&mut self.generics);
        if self.check(&TokenKind::Less) {
            if name.ends_with("#init") {
                return Err(self.error("init requires a concrete signature"));
            }
            self.type_parameters()?;
        }
        let (params, return_type, style) = self.signature(legacy_type)?;
        for (i, t) in self.generics.iter().enumerate() {
            if !params.iter().any(|p| match p.annotation {
                Some(TypeAnnotation::Template(id)) => self.enums[id as usize]
                    .payloads
                    .iter()
                    .any(|t| t.parameter() == Some(i)),
                other => other.and_then(TypeAnnotation::parameter) == Some(i),
            }) {
                return Err(Diagnostic::new(
                    "E4500",
                    t.span,
                    format!(
                        "type parameter '{}' must appear in an input parameter",
                        t.name
                    ),
                ));
            }
        }
        let body = self.function_block(style)?;
        Ok(StmtKind::FuncDef {
            native: None,
            generics: std::mem::replace(&mut self.generics, outer_types).into_boxed_slice(),
            public,
            name,
            return_type,
            params,
            body,
        })
    }

    fn type_parameters(&mut self) -> Result<(), Diagnostic> {
        self.expect(TokenKind::Less)?;
        loop {
            let span = self.current.span;
            let name = self.expect_ident()?;
            if matches!(
                &*name,
                "Array" | "Weak" | "Option" | "Result" | "Some" | "None" | "Ok" | "Err"
            ) || self.record(&name).is_some()
                || self.enumeration(&name).is_some()
                || self.type_variable(&name).is_some()
            {
                return Err(Diagnostic::new(
                    "E4500",
                    span,
                    format!("duplicate or reserved type parameter '{name}'"),
                ));
            }
            if self.generics.len() >= MAX_TYPE_PARAMS {
                return Err(Diagnostic::new(
                    "E4500",
                    span,
                    "at most 16 type parameters per function",
                ));
            }
            let bounds = self.constraints()?;
            self.generics.push(TypeParameter { name, span, bounds });
            if !self.check(&TokenKind::Comma) {
                break;
            }
            self.advance();
        }
        self.expect(TokenKind::Greater)?;
        Ok(())
    }

    fn constraints(&mut self) -> Result<Box<[Constraint]>, Diagnostic> {
        let mut bounds = Vec::new();
        if self.check(&TokenKind::Colon) {
            self.advance();
            loop {
                let span = self.current.span;
                let name = self.type_ident()?;
                let bound = match self.record(&name) {
                    Some(id) if self.records[id as usize].class => Constraint::Object(id),
                    None if &*name == "Number" => Constraint::Number,
                    None if &*name == "Integer" => Constraint::Integer,
                    _ => {
                        return Err(Diagnostic::new(
                            "E4500",
                            span,
                            format!(
                            "unknown constraint '{name}'. Use Number, Integer, a class or a trait"
                        ),
                        ))
                    }
                };
                if bounds.contains(&bound) {
                    return Err(Diagnostic::new(
                        "E4500",
                        span,
                        format!("duplicate constraint '{name}'"),
                    ));
                }
                if let Constraint::Object(id) = bound {
                    if bounds.iter().any(|other| match other {
                        Constraint::Object(other) => {
                            !self.records[id as usize].is_trait
                                && !self.records[*other as usize].is_trait
                        }
                        _ => true,
                    }) {
                        return Err(Diagnostic::new(
                            "E4500",
                            span,
                            "use one class and any number of traits, or one numeric constraint",
                        ));
                    }
                } else if !bounds.is_empty() {
                    return Err(Diagnostic::new(
                        "E4500",
                        span,
                        "use one numeric constraint on its own",
                    ));
                }
                if bounds.len() >= 32 {
                    return Err(Diagnostic::new(
                        "E4500",
                        span,
                        "at most 32 constraints per type parameter",
                    ));
                }
                bounds.push(bound);
                if !self.check(&TokenKind::Plus) {
                    break;
                }
                self.advance();
            }
        }
        Ok(bounds.into_boxed_slice())
    }

    fn type_variable(&self, name: &str) -> Option<u8> {
        self.generics
            .iter()
            .position(|t| &*t.name == name)
            .map(|i| i as u8)
    }

    fn signature(
        &mut self,
        legacy_type: Option<TypeAnnotation>,
    ) -> Result<(Vec<Parameter>, Option<TypeAnnotation>, Returns), Diagnostic> {
        let (params, return_type) = self.plain_signature(legacy_type)?;
        let (result, style) = self.result_signature(return_type)?;
        Ok((params, result, style))
    }

    fn plain_signature(
        &mut self,
        legacy_type: Option<TypeAnnotation>,
    ) -> Result<(Vec<Parameter>, Option<TypeAnnotation>), Diagnostic> {
        self.expect(TokenKind::LeftParen)?;
        let mut params: Vec<Parameter> = Vec::new();
        if !self.check(&TokenKind::RightParen) {
            loop {
                if let TokenKind::Identifier(name) = self.peek_kind() {
                    if params.iter().any(|p| p.name == *name) {
                        return Err(self.error(format!("duplicate parameter '{name}'")));
                    }
                }
                params.push(self.parse_parameter()?);
                if !self.check(&TokenKind::Comma) {
                    break;
                }
                self.advance();
            }
        }

        self.expect(TokenKind::RightParen)?;
        let return_type = if self.check(&TokenKind::Colon) {
            if legacy_type.is_some() {
                return Err(self.error("duplicate return type. Write func name(...): Type"));
            }
            self.advance();
            Some(self.parse_type_annotation()?)
        } else {
            legacy_type
        };
        Ok((params, return_type))
    }

    fn parse_parameter(&mut self) -> Result<Parameter, Diagnostic> {
        let span = self.current.span;
        let name = self.expect_ident()?;
        let annotation = if self.check(&TokenKind::Colon) {
            self.advance();
            if self.check(&TokenKind::TypeVoid) {
                return Err(self.error("parameter cannot have type void"));
            }
            Some(self.parse_type_annotation()?)
        } else {
            None
        };
        Ok(Parameter {
            span,
            name,
            annotation,
        })
    }

    fn close_type(&mut self) -> Result<(), Diagnostic> {
        // In `Array<byte>=array()` the lexer combines the bracket and assignment.
        if self.check(&TokenKind::GreaterEqual) {
            self.current.kind = TokenKind::Equal;
            self.current.span.start += 1;
        } else {
            self.expect(TokenKind::Greater)?;
        }
        Ok(())
    }

    fn payload_type(&mut self, allow_void: bool) -> Result<TypeAnnotation, Diagnostic> {
        if matches!(self.peek_kind(),TokenKind::Identifier(name) if matches!(&**name,"Option"|"Result"))
        {
            return Err(self.error("nested payload enums are not supported"));
        }
        let ty = self.parse_type_annotation()?;
        if matches!(ty, TypeAnnotation::Sum(..)) || (!allow_void && ty == TypeAnnotation::Void) {
            return Err(self.error("expected a non-nested payload type"));
        }
        Ok(ty)
    }

    fn parse_type_annotation(&mut self) -> Result<TypeAnnotation, Diagnostic> {
        if matches!(self.peek_kind(),TokenKind::Identifier(name) if matches!(&**name,"Option"|"Result"))
        {
            let result = matches!(self.peek_kind(),TokenKind::Identifier(n) if &**n=="Result");
            self.advance();
            self.expect(TokenKind::Less)?;
            let success = self.payload_type(result)?;
            let error = if !result {
                TypeAnnotation::Void
            } else if self.check(&TokenKind::Comma) {
                self.advance();
                self.payload_type(false)?
            } else {
                TypeAnnotation::Str
            };
            self.close_type()?;
            return self.sum_annotation(result, success, error);
        }
        if matches!(self.peek_kind(), TokenKind::Identifier(name) if matches!(&**name,"Array"|"Weak"))
        {
            let weak = matches!(self.peek_kind(), TokenKind::Identifier(name) if &**name=="Weak");
            use tara::format::Kind;
            self.advance();
            self.expect(TokenKind::Less)?;
            let annotation = if weak {
                let name = self.type_ident()?;
                let id = self
                    .record(&name)
                    .filter(|&id| self.records[id as usize].class)
                    .ok_or_else(|| self.error("Weak needs a previously declared class"))?;
                TypeAnnotation::Weak(id)
            } else if let TokenKind::Identifier(name) = self.peek_kind() {
                let index = self.type_variable(name).ok_or_else(|| {
                    self.error("expected a numeric, bool or char array element type")
                })?;
                self.advance();
                TypeAnnotation::ArrayParam(index)
            } else {
                let element = match self.peek_kind() {
                    TokenKind::Fixed(k) => *k,
                    TokenKind::TypeInt => Kind::Int,
                    TokenKind::TypeFloat => Kind::Float,
                    TokenKind::TypeBool => Kind::Bool,
                    TokenKind::TypeChar => Kind::Char,
                    _ => {
                        return Err(
                            self.error("expected a numeric, bool or char array element type")
                        )
                    }
                };
                self.advance();
                TypeAnnotation::Array(element)
            };
            self.close_type()?;
            return Ok(annotation);
        }
        if matches!(self.peek_kind(),TokenKind::Identifier(n) if self.module.is_namespace(n)) {
            let span = self.current.span;
            let name = self.type_ident()?;
            if let Some(id) = self.record(&name) {
                return Ok(self.records[id as usize].annotation(id));
            }
            if let Some(id) = self.enumeration(&name) {
                return Ok(self.enums[id as usize].annotation(id));
            }
            return Err(Diagnostic::new("E1001", span, "expected an imported type"));
        }
        let annotation = match self.peek_kind() {
            TokenKind::Identifier(name) if self.type_variable(name).is_some() => {
                TypeAnnotation::Param(self.type_variable(name).unwrap())
            }
            TokenKind::Identifier(name) if self.enumeration(name).is_some() => {
                let id = self.enumeration(name).unwrap();
                self.enums[id as usize].annotation(id)
            }
            TokenKind::Identifier(name) if self.record(name).is_some() => {
                let id = self.record(name).unwrap();
                self.records[id as usize].annotation(id)
            }
            TokenKind::Fixed(kind) => TypeAnnotation::Fixed(*kind),
            TokenKind::TypeInt => TypeAnnotation::Int,
            TokenKind::TypeFloat => TypeAnnotation::Float,
            TokenKind::TypeBool => TypeAnnotation::Bool,
            TokenKind::TypeChar => TypeAnnotation::Char,
            TokenKind::TypeText => TypeAnnotation::Text,
            TokenKind::TypeJson => TypeAnnotation::Json,
            TokenKind::TypeString => TypeAnnotation::Str,
            TokenKind::TypeVoid => TypeAnnotation::Void,
            _ => {
                let tok = &self.current;
                return Err(Diagnostic::new(
                    "E1001",
                    tok.span,
                    format!("expected a type but found '{}'", tok.kind),
                ));
            }
        };
        self.advance();
        Ok(annotation)
    }

    fn parse_expr_stmt(&mut self) -> Result<StmtKind, Diagnostic> {
        let expr = self.parse_expr()?;
        if matches!(expr.kind, ExprKind::Try(_)) && (self.word("as") || self.word("catch")) {
            return self.try_catch(expr);
        }
        Ok(StmtKind::Expression(expr))
    }

    // Recursive descent uses the host stack. Fail before exhausting it.
    fn nested<T>(
        &mut self,
        parse: fn(&mut Self) -> Result<T, Diagnostic>,
    ) -> Result<T, Diagnostic> {
        if self.depth >= 96 {
            return Err(self.error("syntax nesting limit exceeded"));
        }
        self.depth += 1;
        let result = parse(self);
        self.depth -= 1;
        result
    }

    fn parse_block(&mut self) -> Result<Vec<Stmt>, Diagnostic> {
        self.nested(Self::parse_block_inner)
    }

    fn parse_block_inner(&mut self) -> Result<Vec<Stmt>, Diagnostic> {
        self.expect(TokenKind::LeftBrace)?;
        let mut stmts = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.at_end() {
            if self.check(&TokenKind::Semicolon) {
                self.advance();
                continue;
            }
            let start = self.lambdas.len();
            let stmt = self.parse_stmt()?;
            stmts.extend(self.lambdas.drain(start..));
            stmts.push(stmt);
        }
        self.expect(TokenKind::RightBrace)?;
        Ok(stmts)
    }

    fn parse_expr(&mut self) -> Result<Expr, Diagnostic> {
        self.parse_assignment()
    }

    fn parse_assignment(&mut self) -> Result<Expr, Diagnostic> {
        self.nested(Self::parse_assignment_inner)
    }

    fn parse_assignment_inner(&mut self) -> Result<Expr, Diagnostic> {
        if self.lambda_prefix() {
            return self.lambda();
        }
        let lhs = self.parse_binary(1)?;

        let op = match self.peek_kind() {
            TokenKind::Equal => None,
            TokenKind::Compound(c) => Some(match c {
                '+' => BinOp::Add,
                '-' => BinOp::Sub,
                '*' => BinOp::Mul,
                '/' => BinOp::Div,
                '%' => BinOp::Mod,
                _ => unreachable!("lexer only emits arithmetic assignments"),
            }),
            _ => return Ok(lhs),
        };
        let span = self.advance().span;
        let ExprKind::Identifier(name) = lhs.kind else {
            return Err(Diagnostic::new(
                "E1001",
                lhs.span,
                "invalid assignment target",
            ));
        };
        let mut rhs = self.parse_assignment()?;
        // A name has no side effects. Evaluate its old value before the RHS.
        if let Some(op) = op {
            rhs = Expr::new(
                span,
                ExprKind::BinaryOp {
                    left: Box::new(Expr::new(lhs.span, ExprKind::Identifier(name.clone()))),
                    op,
                    right: Box::new(rhs),
                },
            );
        }
        Ok(Expr::new(
            lhs.span,
            ExprKind::Assignment {
                name,
                value: Box::new(rhs),
            },
        ))
    }

    // Higher precedence binds more tightly. Parsing the right operand
    // one level higher keeps operators of equal precedence left associative.
    fn parse_binary(&mut self, minimum: u8) -> Result<Expr, Diagnostic> {
        let mut left = self.parse_unary()?;
        let mut chain = 0;
        loop {
            let (op, precedence) = match self.peek_kind() {
                TokenKind::OrOr | TokenKind::Or => (BinOp::LogicalOr, 1),
                TokenKind::AndAnd | TokenKind::And => (BinOp::LogicalAnd, 2),
                TokenKind::DoubleEqual => (BinOp::Eq, 3),
                TokenKind::NotEqual => (BinOp::NotEq, 3),
                TokenKind::Less => (BinOp::Lt, 3),
                TokenKind::LessEqual => (BinOp::LtEq, 3),
                TokenKind::Greater => (BinOp::Gt, 3),
                TokenKind::GreaterEqual => (BinOp::GtEq, 3),
                TokenKind::Plus => (BinOp::Add, 4),
                TokenKind::Minus => (BinOp::Sub, 4),
                TokenKind::Star => (BinOp::Mul, 5),
                TokenKind::Slash => (BinOp::Div, 5),
                TokenKind::Percent => (BinOp::Mod, 5),
                _ => break,
            };
            if precedence < minimum {
                break;
            }
            // Left-deep trees also recurse on drop.
            chain += 1;
            if chain > 128 {
                return Err(self.error("binary expression too long"));
            }
            let span = self.advance().span;
            let right = self.parse_binary(precedence + 1)?;
            left = Expr::new(
                span,
                ExprKind::BinaryOp {
                    left: Box::new(left),
                    op,
                    right: Box::new(right),
                },
            );
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, Diagnostic> {
        self.nested(Self::parse_unary_inner)
    }

    fn parse_unary_inner(&mut self) -> Result<Expr, Diagnostic> {
        // Contextual prefixes leave ordinary identifiers and calls intact.
        if (self.word("spawn") || self.word("await"))
            && matches!(self.next_kind(), TokenKind::Identifier(_))
        {
            let op = if self.word("spawn") {
                "#spawn"
            } else {
                "#await"
            };
            let span = self.advance().span;
            let operand = self.parse_unary()?;
            return Ok(Expr::new(
                span,
                ExprKind::Call {
                    callee: Reference::from(Rc::from(op)),
                    args: vec![operand],
                    type_args: Box::default(),
                },
            ));
        }
        if self.word("try") {
            match self.next_kind() {
                TokenKind::Identifier(_) => {
                    let span = self.advance().span;
                    let operand = self.parse_unary()?;
                    return Ok(Expr::new(span, ExprKind::Try(Box::new(operand))));
                }
                TokenKind::LeftBrace => return Err(Diagnostic::new("E4603",self.current.span,"put the call after try, for example 'try read() as value { ... } catch message { ... }'")),
                _ => {}
            }
        }
        let op = match self.peek_kind() {
            TokenKind::Minus => Some(UnOp::Neg),
            TokenKind::Not => Some(UnOp::Not),
            _ => None,
        };

        if let Some(op) = op {
            let span = self.advance().span;
            // The magnitude of i64::MIN is one larger than i64::MAX.
            if op == UnOp::Neg
                && self.peek_kind() == &TokenKind::Integer(i64::MIN.unsigned_abs() as u128)
            {
                self.advance();
                return Ok(Expr::new(span, ExprKind::Integer(i64::MIN)));
            }
            let operand = self.parse_unary()?;
            Ok(Expr::new(
                span,
                ExprKind::UnaryOp {
                    op,
                    operand: Box::new(operand),
                },
            ))
        } else {
            let span = self.current.span;
            let primary = Expr::new(span, self.parse_primary()?);
            if self.check(&TokenKind::Question) {
                Ok(Expr::new(
                    self.advance().span,
                    ExprKind::Propagate(Box::new(primary)),
                ))
            } else {
                Ok(primary)
            }
        }
    }

    // A '<' after a name can still be a comparison, including x < int32(4).
    // Commit only to a complete list of recognized types followed by '('.
    fn call_types(&mut self) -> Result<Box<[TypeAnnotation]>, Diagnostic> {
        if !self.check(&TokenKind::Less) {
            return Ok(Box::default());
        }
        let start = self.advance();
        let original_enums = self.enums.len();
        let mut types = vec![];
        while self.peek_is_type()
            || matches!(self.peek_kind(),TokenKind::Identifier(name)
            if matches!(&**name, "Array" | "Weak" | "Option" | "Result") || self.type_variable(name).is_some()
            || self.module.is_namespace(name) || self.record(name).is_some() || self.enumeration(name).is_some())
        {
            let Ok(ty) = self.parse_type_annotation() else {
                break;
            };
            if types.len() == MAX_TYPE_PARAMS {
                return Err(Diagnostic::new(
                    "E4501",
                    start.span,
                    "at most 16 type arguments",
                ));
            }
            types.push(ty);
            if self.check(&TokenKind::Greater) {
                self.advance();
                if self.check(&TokenKind::LeftParen) {
                    if types.contains(&TypeAnnotation::Void) {
                        return Err(Diagnostic::new(
                            "E4501",
                            start.span,
                            "void cannot be a type argument",
                        ));
                    }
                    return Ok(types.into_boxed_slice());
                }
                break;
            }
            if !self.check(&TokenKind::Comma) {
                break;
            }
            self.advance();
        }
        self.enums.truncate(original_enums);
        self.lexer.rewind_after(&start);
        self.current = start;
        Ok(Box::default())
    }

    fn case(&mut self, family: Family, tag: u16, required: bool) -> Result<ExprKind, Diagnostic> {
        if required != self.check(&TokenKind::LeftParen) {
            return Err(Diagnostic::new(
                "E4600",
                self.current.span,
                if required {
                    "variant requires one payload in parentheses"
                } else {
                    "this variant takes no payload"
                },
            ));
        }
        let payload = if required {
            self.advance();
            if family == Family::Result && tag == 0 && self.check(&TokenKind::RightParen) {
                self.advance();
                return Ok(ExprKind::Case(family, tag, None));
            }
            let value = self.parse_expr()?;
            self.expect(TokenKind::RightParen)?;
            Some(Box::new(value))
        } else {
            None
        };
        Ok(ExprKind::Case(family, tag, payload))
    }

    fn parse_primary(&mut self) -> Result<ExprKind, Diagnostic> {
        match self.peek_kind() {
            TokenKind::Fixed(_) | TokenKind::TypeInt | TokenKind::TypeFloat => {
                let target = match self.advance().kind {
                    TokenKind::Fixed(k) => k,
                    TokenKind::TypeInt => tara::format::Kind::Int,
                    TokenKind::TypeFloat => tara::format::Kind::Float,
                    _ => unreachable!(),
                };
                self.expect(TokenKind::LeftParen)?;
                let operand = Box::new(self.parse_expr()?);
                self.expect(TokenKind::RightParen)?;
                Ok(ExprKind::Cast { target, operand })
            }
            TokenKind::Invalid(message) => Err(self.error(*message)),
            TokenKind::Integer(n) => {
                let value = match i64::try_from(*n) {
                    Ok(i) => ExprKind::Integer(i),
                    Err(_) => ExprKind::Wide(*n),
                };
                self.advance();
                Ok(value)
            }
            TokenKind::Float(n) => {
                let value = *n;
                self.advance();
                Ok(ExprKind::Float(value))
            }
            TokenKind::Boolean(b) => {
                let value = *b;
                self.advance();
                Ok(ExprKind::Boolean(value))
            }
            TokenKind::Nil => {
                self.advance();
                Ok(ExprKind::Nil)
            }
            TokenKind::Char(ch) => {
                let value = *ch;
                self.advance();
                Ok(ExprKind::Char(value))
            }
            TokenKind::StringLit(_) => {
                let tok = self.advance();
                match tok.kind {
                    TokenKind::StringLit(s) => Ok(ExprKind::StringLit(s)),
                    _ => unreachable!(),
                }
            }
            TokenKind::Identifier(_) => {
                let tok = self.advance();
                let name = match tok.kind {
                    TokenKind::Identifier(n) => n,
                    _ => unreachable!(),
                };
                let name = self.qualified(name, tok.span)?;
                match &*name {
                    "Some" => return self.case(Family::Option, 0, true),
                    "None" => return self.case(Family::Option, 1, false),
                    "Ok" => return self.case(Family::Result, 0, true),
                    "Err" => return self.case(Family::Result, 1, true),
                    _ => {}
                }
                if let Some(id) = self.enumeration(&name) {
                    self.expect(TokenKind::Dot)?;
                    let span = self.current.span;
                    let variant = self.expect_ident()?;
                    if !self.enums[id as usize].variants.contains(&variant) {
                        return Err(Diagnostic::new(
                            "E4203",
                            span,
                            format!("unknown variant '{name}.{variant}'"),
                        ));
                    }
                    let def = &self.enums[id as usize];
                    if !def.payloads.is_empty() {
                        let tag = def.variants.iter().position(|v| v == &variant).unwrap();
                        let required = def.payloads[tag] != TypeAnnotation::Void;
                        return self.case(Family::Named(id), tag as u16, required);
                    }
                    return Ok(ExprKind::Variant(id, variant));
                }
                let mut reference = Reference::from(name);
                if self.check(&TokenKind::Dot) {
                    self.advance();
                    reference.member = Some(self.expect_ident()?);
                }
                let type_args = self.call_types()?;
                if self.check(&TokenKind::LeftParen) {
                    self.advance();
                    let args = self.parse_expr_list(TokenKind::RightParen)?;
                    self.expect(TokenKind::RightParen)?;
                    if reference.member.is_none() {
                        if let Some(id) = self.record(&reference.text) {
                            if !type_args.is_empty() {
                                return Err(Diagnostic::new(
                                    "E4501",
                                    tok.span,
                                    "constructors do not take type arguments",
                                ));
                            }
                            if self.records[id as usize].abstract_type {
                                return Err(Diagnostic::new(
                                    "E4402",
                                    tok.span,
                                    "cannot construct an abstract type",
                                ));
                            }
                            if self.records[id as usize].class {
                                reference.text =
                                    format!("{}#init", self.records[id as usize].name).into();
                            } else {
                                return Ok(ExprKind::Construct(id, args));
                            }
                        }
                    }
                    Ok(ExprKind::Call {
                        type_args,
                        callee: reference,
                        args,
                    })
                } else {
                    Ok(ExprKind::Identifier(reference))
                }
            }
            TokenKind::LeftParen => {
                self.advance();
                let inner = self.parse_expr()?;
                self.expect(TokenKind::RightParen)?;
                Ok(ExprKind::Grouped(Box::new(inner)))
            }
            TokenKind::Unknown(ch) => {
                let tok = &self.current;
                Err(Diagnostic::new(
                    "E1001",
                    tok.span,
                    format!("unknown character '{}'", ch),
                ))
            }
            _ => {
                let tok = &self.current;
                Err(Diagnostic::new(
                    "E1001",
                    tok.span,
                    format!(
                        "unexpected '{}' — expected a literal, identifier, or '('",
                        tok.kind
                    ),
                ))
            }
        }
    }

    fn parse_expr_list(&mut self, terminator: TokenKind) -> Result<Vec<Expr>, Diagnostic> {
        let mut exprs = Vec::new();
        if !self.check(&terminator) {
            exprs.push(self.parse_expr()?);
            while self.check(&TokenKind::Comma) {
                self.advance();
                exprs.push(self.parse_expr()?);
            }
        }
        Ok(exprs)
    }

    fn error(&self, message: impl Into<String>) -> Diagnostic {
        let tok = &self.current;
        Diagnostic::new("E1001", tok.span, message)
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.current.kind
    }

    fn peek_is_type(&self) -> bool {
        matches!(
            self.peek_kind(),
            TokenKind::Fixed(_)
                | TokenKind::TypeInt
                | TokenKind::TypeFloat
                | TokenKind::TypeBool
                | TokenKind::TypeChar
                | TokenKind::TypeText
                | TokenKind::TypeJson
                | TokenKind::TypeString
                | TokenKind::TypeVoid
        )
    }

    fn check(&self, expected: &TokenKind) -> bool {
        std::mem::discriminant(self.peek_kind()) == std::mem::discriminant(expected)
    }

    fn advance(&mut self) -> Token {
        std::mem::replace(&mut self.current, self.lexer.next_token())
    }

    fn expect(&mut self, expected: TokenKind) -> Result<Token, Diagnostic> {
        if self.check(&expected) {
            Ok(self.advance())
        } else {
            let tok = &self.current;
            Err(Diagnostic::new(
                "E1001",
                tok.span,
                format!("expected '{}' but found '{}'", expected.display(), tok.kind),
            ))
        }
    }

    fn expect_ident(&mut self) -> Result<Rc<str>, Diagnostic> {
        if matches!(self.peek_kind(), TokenKind::Identifier(_)) {
            let tok = self.advance();
            match tok.kind {
                TokenKind::Identifier(name) => Ok(name),
                _ => unreachable!(),
            }
        } else {
            let tok = &self.current;
            Err(Diagnostic::new(
                "E1001",
                tok.span,
                format!("expected identifier but found '{}'", tok.kind),
            ))
        }
    }

    fn at_end(&self) -> bool {
        matches!(self.peek_kind(), TokenKind::Eof)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_if_else_and_logical_and_modulo_ops() {
        let source = "make x = 1; if (x < 2) { show(1); } else { show(2); } make y = 5 % 2; make z = true and false; make w = true || false;";
        let mut parser = Parser::new(Lexer::new(source));
        let program = parser.parse_program().expect("program should parse");
        assert_eq!(program.stmts.len(), 5);
    }
}
