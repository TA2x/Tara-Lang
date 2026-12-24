//! Resolve imports statically. Only visible type names participate in parsing.
//! Value lookup stays lexical until the resolver reaches the file scope.
use super::*;
use crate::{
    diagnostic::Span,
    project::{Import, Sources},
};
use std::collections::{HashMap, HashSet};

type Names = HashMap<Rc<str>, Rc<str>>;

use crate::ast::Bindings;

#[derive(Default)]
struct Exports {
    standard: bool,
    names: Names,
    types: HashSet<Rc<str>>,
}
impl Exports {
    fn member(&self, name: &str, span: Span) -> Result<Rc<str>, Diagnostic> {
        self.names.get(name).cloned().ok_or_else(|| {
            let mut message = format!("no public declaration named '{name}' in this module");
            if self.standard {
                let target = if name.eq_ignore_ascii_case("prompt") {
                    "Input"
                } else {
                    name
                };
                if let Some(found) = self
                    .names
                    .keys()
                    .find(|key| key.eq_ignore_ascii_case(target))
                {
                    message.push_str(&format!(". Use '{found}'"));
                }
            }
            Diagnostic::new("E4703", span, message)
        })
    }
}

#[derive(Default)]
struct Tree {
    children: HashMap<Rc<str>, Rc<Tree>>,
    exports: Option<Rc<Exports>>,
}

#[derive(Default)]
pub(super) struct Namespace {
    prefix: String,
    imports: Tree,
    types: Names,
    values: Bindings,
    exports: Exports,
}

fn conflict(name: &str, span: Span) -> Diagnostic {
    Diagnostic::new(
        "E4704",
        span,
        format!("'{name}' is already bound. Choose a different import alias"),
    )
}
fn reserved(name: &str) -> bool {
    matches!(
        name,
        "Some"
            | "None"
            | "Ok"
            | "Err"
            | "Option"
            | "Result"
            | "Array"
            | "Weak"
            | "self"
            | "super"
            | "import"
            | "from"
            | "as"
    )
}
impl Namespace {
    fn link(&mut self, import: &Import, exports: &Rc<Exports>) -> Result<(), Diagnostic> {
        if import.members.is_empty() {
            let path = import.alias.as_deref().unwrap_or(&import.path);
            let first = path.split('.').next().unwrap();
            if reserved(first) || self.values.reserved.contains(first) && !self.is_namespace(first)
            {
                return Err(conflict(first, import.span));
            }
            self.values.reserved.insert(first.into());
            let mut tree = &mut self.imports;
            for part in path.split('.') {
                if tree.exports.is_some() {
                    return Err(conflict(path, import.span));
                }
                tree = Rc::get_mut(tree.children.entry(part.into()).or_default())
                    .expect("imports are linked before parsing");
            }
            if tree.exports.is_some() || !tree.children.is_empty() {
                return Err(conflict(path, import.span));
            }
            tree.exports = Some(exports.clone());
        } else {
            for (name, local, span) in &import.members {
                let symbol = exports.member(name, *span)?;
                if reserved(local) || !self.values.reserved.insert(local.clone()) {
                    return Err(conflict(local, *span));
                }
                if exports.types.contains(name) {
                    self.types.insert(local.clone(), symbol);
                } else {
                    self.values.globals.insert(local.clone(), symbol);
                }
            }
        }
        Ok(())
    }

    pub(super) fn type_name<'a>(&'a self, name: &'a str) -> &'a str {
        self.types.get(name).map_or(name, |n| n.as_ref())
    }
    pub(super) fn is_namespace(&self, name: &str) -> bool {
        self.imports.children.contains_key(name)
    }

    fn symbol(&self, name: &Rc<str>) -> Rc<str> {
        if self.prefix.is_empty() {
            name.clone()
        } else {
            format!("{}{name}", self.prefix).into()
        }
    }

    pub(super) fn define_type(&mut self, name: Rc<str>, span: Span) -> Result<Rc<str>, Diagnostic> {
        if self.values.globals.contains_key(&name) || !self.values.reserved.insert(name.clone()) {
            return Err(conflict(&name, span));
        }
        let symbol = self.symbol(&name);
        self.types.insert(name, symbol.clone());
        Ok(symbol)
    }
}

impl<'src> Parser<'src> {
    pub(super) fn word(&self, word: &str) -> bool {
        matches!(self.peek_kind(),TokenKind::Identifier(n) if &**n==word)
    }

    fn alias(&mut self) -> Result<Option<Rc<str>>, Diagnostic> {
        if !self.word("as") {
            return Ok(None);
        }
        self.advance();
        Ok(Some(self.expect_ident()?))
    }

    pub fn header(&mut self) -> Result<(Vec<Import>, usize), Diagnostic> {
        let mut imports = Vec::new();
        while self.word("import") || self.word("from") {
            let selective = self.word("from");
            self.advance();
            let span = self.current.span;
            let mut path = self.expect_ident()?.to_string();
            let mut depth = 1;
            while self.check(&TokenKind::Dot) {
                depth += 1;
                if depth > 64 {
                    return Err(Diagnostic::new(
                        "E4702",
                        span,
                        "module path exceeds 64 components",
                    ));
                }
                self.advance();
                path.push('.');
                path.push_str(&self.expect_ident()?);
            }
            let mut members = Vec::new();
            let mut alias = None;
            if selective {
                if !self.word("import") {
                    return Err(self.error("expected import after the module path"));
                }
                self.advance();
                loop {
                    let at = self.current.span;
                    let name = self.expect_ident()?;
                    let local = self.alias()?.unwrap_or_else(|| name.clone());
                    members.push((name, local, at));
                    if !self.check(&TokenKind::Comma) {
                        break;
                    }
                    self.advance();
                }
            } else {
                alias = self.alias()?;
            }
            imports.push(Import {
                path,
                span,
                members,
                alias,
                file: 0,
            });
            if self.check(&TokenKind::Semicolon) {
                self.advance();
            }
        }
        Ok((imports, self.current.span.start as usize))
    }

    // A module prefix can only denote a public symbol. Leave any further
    // dot for ordinary enum patterns, fields and method calls.
    pub(super) fn qualified(&mut self, name: Rc<str>, span: Span) -> Result<Rc<str>, Diagnostic> {
        let Some(mut tree) = self.module.imports.children.get(&name).cloned() else {
            return Ok(name);
        };
        loop {
            self.expect(TokenKind::Dot)?;
            let at = self.current.span;
            let next = self.expect_ident()?;
            if let Some(exports) = &tree.exports {
                return exports.member(&next, at);
            }
            tree = tree.children.get(&next).cloned().ok_or_else(|| {
                Diagnostic::new("E4703", span, format!("unknown imported module '{next}'"))
            })?;
        }
    }

    pub(super) fn type_ident(&mut self) -> Result<Rc<str>, Diagnostic> {
        let span = self.current.span;
        let name = self.expect_ident()?;
        self.qualified(name, span)
    }

    pub fn project(sources: &'src Sources) -> Result<Program, Diagnostic> {
        Self::project_with_symbols(sources, None)
    }

    pub fn project_with_symbols(
        sources: &'src Sources,
        mut query: Option<(usize, &mut crate::packages::Symbols)>,
    ) -> Result<Program, Diagnostic> {
        let mut parser = Self::new(Lexer::new(""));
        let mut program = Program::new();
        let mut exports = Vec::new();
        for (id, file) in sources.0.iter().enumerate() {
            let library = id + 1 < sources.0.len();
            parser.module.exports.standard = file.standard.is_some();
            if file.standard.as_deref() == Some("Collections") {
                for name in ["Range", "Sum", "Contains", "Sort", "Reverse"] {
                    parser
                        .module
                        .exports
                        .names
                        .insert(name.into(), format!("#Collections.{name}").into());
                }
            }
            parser.lexer = Lexer::file(file);
            parser.current = parser.lexer.next_token();
            if sources.0.len() > 1 {
                parser.module.prefix = format!("m{id}::");
            }
            for import in &file.imports {
                parser.module.link(import, &exports[import.file])?;
            }
            let symbols = query
                .as_mut()
                .filter(|(index, _)| *index == id)
                .map(|(_, names)| &mut **names);
            parser.unit(&mut program, library, symbols)?;
            let module = std::mem::take(&mut parser.module);
            if sources.0.len() > 1 {
                program.modules.insert(file.base, module.values);
            }
            exports.push(Rc::new(module.exports));
        }
        program.enums = parser.enums;
        program.records = parser.records;
        Ok(program)
    }

    #[cfg(test)]
    pub fn parse_program(&mut self) -> Result<Program, Diagnostic> {
        let mut program = Program::new();
        self.unit(&mut program, false, None)?;
        program.enums = std::mem::take(&mut self.enums);
        program.records = std::mem::take(&mut self.records);
        Ok(program)
    }

    fn native_declaration(&mut self, span: Span, public: bool) -> Result<Stmt, Diagnostic> {
        use TypeAnnotation::*;
        let standard = self.module.exports.standard;
        let supported = |ty| match ty {
            Json => standard,
            Int | Float | Bool | Char | Str => true,
            Fixed(kind) => tara::native::scalar(kind),
            _ => false,
        };
        self.advance();
        let TokenKind::StringLit(package) = self.advance().kind else {
            unreachable!()
        };
        self.expect(TokenKind::Func)?;
        let name = self.expect_ident()?;
        let invalid = |message| Diagnostic::new("E4800", span, message);
        if !tara::native::identifier(&package) || !tara::native::identifier(&name) {
            return Err(invalid("use a simple ASCII identifier of up to 128 characters for each native package and function"));
        }
        if self.check(&TokenKind::Less) {
            return Err(invalid("native functions need concrete types"));
        }
        let (params, result) = self.plain_signature(None)?;
        if params.len() > tara::native::abi::MAX_ARGS {
            return Err(invalid("native functions take at most 16 parameters"));
        }
        for p in &params {
            if !p.annotation.is_some_and(supported) {
                return Err(Diagnostic::new(
                    "E4800",
                    p.span,
                    "give each native parameter a number type up to 64 bits, bool, char or String",
                ));
            }
        }
        let Some(mut output) = result.filter(|&ty| ty == Void || supported(ty)) else {
            return Err(invalid(
                "specify a native return type such as int, float, String or void",
            ));
        };
        if self.word("throws") {
            self.advance();
            if self.check(&TokenKind::TypeString) {
                self.advance();
            } else if self.peek_is_type() {
                return Err(invalid(
                    "native functions use String errors. Write throws on its own",
                ));
            }
            output = self.sum_annotation(true, output, Str)?;
        }
        if self.check(&TokenKind::LeftBrace) {
            return Err(invalid(
                "native declarations have no body. Put the implementation in the adapter",
            ));
        }
        Ok(Stmt::new(
            span,
            StmtKind::FuncDef {
                native: Some(if self.module.exports.standard {
                    format!("@{package}").into()
                } else {
                    package.into()
                }),
                generics: Box::default(),
                public,
                name,
                return_type: Some(output),
                params,
                body: vec![],
            },
        ))
    }

    fn unit(
        &mut self,
        program: &mut Program,
        library: bool,
        mut symbols: Option<&mut crate::packages::Symbols>,
    ) -> Result<(), Diagnostic> {
        while !self.at_end() {
            if self.check(&TokenKind::Semicolon) {
                self.advance();
                continue;
            }
            let span = self.current.span;
            if self.word("import") || self.word("from") {
                return Err(Diagnostic::new(
                    "E4700",
                    span,
                    "put imports at the start of the file",
                ));
            }
            let public = self.check(&TokenKind::Public);
            if public {
                self.advance();
            }
            let ty = match self.peek_kind() {
                TokenKind::Enum => {
                    self.parse_enum()?;
                    Some(self.enums.last().unwrap().name.clone())
                }
                TokenKind::Struct | TokenKind::Class | TokenKind::Abstract | TokenKind::Trait => {
                    self.parse_record(&mut program.stmts)?;
                    Some(self.records.last().unwrap().name.clone())
                }
                _ => None,
            };
            if let Some(symbol) = ty {
                if public {
                    let name: Rc<str> = symbol.strip_prefix(&self.module.prefix).unwrap().into();
                    if let Some(names) = symbols.as_deref_mut() {
                        let kind = if self.enums.last().is_some_and(|v| v.name == symbol) {
                            "Enum"
                        } else {
                            let record = self.records.last().unwrap();
                            if record.is_trait {
                                "Interface"
                            } else if record.class {
                                "Class"
                            } else {
                                "Struct"
                            }
                        };
                        names.insert(name.to_string(), kind);
                    }
                    self.module.exports.types.insert(name.clone());
                    self.module.exports.names.insert(name, symbol);
                }
                continue;
            }
            let native = self.word("native") && matches!(self.next_kind(), TokenKind::StringLit(_));
            if !native
                && (public || library)
                && !matches!(self.peek_kind(), TokenKind::Func | TokenKind::Const)
            {
                return Err(Diagnostic::new(
                    "E4705",
                    span,
                    "expected 'func', 'const', 'struct', 'enum', 'class' or 'trait' at module scope",
                ));
            }
            let mut stmt = if native {
                self.native_declaration(span, public)?
            } else {
                self.parse_stmt()?
            };
            program.stmts.append(&mut self.lambdas);
            if public {
                stmt.span = span;
            }
            let kind = if matches!(stmt.kind, StmtKind::FuncDef { .. }) {
                "Function"
            } else {
                "Constant"
            };
            let name = match &mut stmt.kind {
                StmtKind::FuncDef {
                    name,
                    public: export,
                    ..
                } => {
                    *export = public;
                    name
                }
                StmtKind::Make {
                    name,
                    constant,
                    init,
                    ..
                } => {
                    if (library || public) && (!*constant || !literal(init)) {
                        return Err(Diagnostic::new("E4705",init.span,"use a scalar literal for a module constant or put the computation in a function"));
                    }
                    name
                }
                _ => {
                    program.stmts.push(stmt);
                    continue;
                }
            };
            if !self.module.prefix.is_empty() && self.module.values.reserved.contains(name) {
                return Err(conflict(name, span));
            }
            if library {
                if reserved(name) {
                    return Err(conflict(name, span));
                }
                let symbol = self.module.symbol(name);
                if public {
                    if let Some(names) = symbols.as_deref_mut() {
                        names.insert(name.to_string(), kind);
                    }
                    self.module
                        .exports
                        .names
                        .insert(name.clone(), symbol.clone());
                }
                self.module
                    .values
                    .globals
                    .insert(name.clone(), symbol.clone());
                *name = symbol;
            }
            program.stmts.push(stmt);
        }
        Ok(())
    }
}

pub fn literal(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Integer(_)
        | ExprKind::Wide(_)
        | ExprKind::Float(_)
        | ExprKind::StringLit(_)
        | ExprKind::Boolean(_)
        | ExprKind::Char(_)
        | ExprKind::Nil
        | ExprKind::Variant(..) => true,
        ExprKind::UnaryOp {
            op: UnOp::Neg,
            operand,
        } => matches!(
            operand.kind,
            ExprKind::Integer(_) | ExprKind::Wide(_) | ExprKind::Float(_)
        ),
        _ => false,
    }
}
