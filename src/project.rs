//! Load local modules once, in dependency order. Spans use one virtual byte
//! range per file, with a spare byte for EOF. The source text stays separate.
pub(crate) mod standard;
use crate::packages::Project;
use crate::{
    diagnostic::{Diagnostic, Span},
    lexer::Lexer,
    parser::Parser,
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    rc::Rc,
};

pub struct Import {
    pub path: String,
    pub alias: Option<Rc<str>>,
    pub members: Vec<(Rc<str>, Rc<str>, Span)>,
    pub span: Span,
    pub file: usize,
}

pub struct File {
    pub standard: Option<String>,
    pub path: String,
    pub text: String,
    pub base: u32,
    pub body: usize,
    pub imports: Vec<Import>,
}

#[derive(Default)]
pub struct Sources(pub Vec<File>);

impl Sources {
    pub fn load(path: &str, text: String) -> Result<Self, String> {
        let entry = Path::new(path);
        let parent = entry
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let projects = if matches!(Lexer::new(&text).next_token().kind,crate::token::TokenKind::Identifier(ref word) if matches!(word.as_ref(),"import"|"from"))
        {
            let root = parent.canonicalize().map_err(|e| e.to_string())?;
            Project::open(&root).map_err(|e| {
                Diagnostic::new("E4706", Span { start: 0, end: 0 }, e.to_string())
                    .render(path, &text)
            })?
        } else {
            None
        };
        let mut loader = Loader {
            project: projects.as_ref(),
            ..Default::default()
        };
        loader.visit(entry, text, 0, None, None)?;
        Ok(loader.sources)
    }

    pub fn package_symbols(
        project: &Project,
        id: &str,
    ) -> Result<crate::packages::Symbols, String> {
        let mut loader = Loader {
            project: Some(project),
            ..Default::default()
        };
        let index = loader.package(id, "lib.tara", 1)?;
        loader.visit(Path::new("<query>"), String::new(), 0, None, None)?;
        let mut symbols = crate::packages::Symbols::new();
        Parser::project_with_symbols(&loader.sources, Some((index, &mut symbols)))
            .map_err(|e| e.report(&loader.sources))?;
        Ok(symbols)
    }

    pub fn validate_packages(project: &Project) -> Result<(), String> {
        let mut loader = Loader {
            project: Some(project),
            ..Default::default()
        };
        for id in project.origins() {
            loader.package(id, "lib.tara", 1)?;
        }
        // Parse every package as a library, including unused dependencies.
        loader.visit(Path::new("<check>"), String::new(), 0, None, None)?;
        let sources = loader.sources;
        let program = Parser::project(&sources)
            .and_then(crate::resolver::resolve)
            .map_err(|e| e.report(&sources))?;
        let checked = crate::types::check(&program).map_err(|e| e.report(&sources))?;
        for name in checked
            .external_packages()
            .collect::<std::collections::BTreeSet<_>>()
        {
            println!("Native binding '{name}' declared. Review required adapters with Tara libs before running.");
        }
        Ok(())
    }

    pub fn locate(&self, span: Span) -> (&str, &str, Span) {
        let i = self.0.partition_point(|f| f.base <= span.start) - 1;
        let f = &self.0[i];
        (
            &f.path,
            &f.text,
            Span {
                start: span.start - f.base,
                end: span.end - f.base,
            },
        )
    }
}

#[derive(Default)]
struct Loader<'a> {
    project: Option<&'a Project>,
    bundled: HashMap<(String, String), Option<usize>>,
    package_bytes: usize,
    root: PathBuf,
    // None means this path is still on the active import chain.
    seen: HashMap<PathBuf, Option<usize>>,
    standard: HashMap<String, usize>,
    sources: Sources,
    size: u64,
}

impl Loader<'_> {
    fn at_limit(&self, depth: usize) -> bool {
        depth >= 63 || self.seen.len() + self.standard.len() + self.bundled.len() >= 1024
    }
    fn package(&mut self, id: &str, key: &str, depth: usize) -> Result<usize, String> {
        let pair = (id.to_owned(), key.to_owned());
        if let Some(index) = self.bundled.get(&pair) {
            return index.ok_or_else(|| format!("circular import of '{id}/{key}'"));
        }
        if self.at_limit(depth - 1) {
            return Err("project exceeds 64 levels or 1024 files".into());
        }
        self.bundled.insert(pair.clone(), None);
        let source = self
            .project
            .unwrap()
            .source(id, key)
            .map_err(|e| e.to_string())?;
        self.package_bytes += source.len();
        if self.package_bytes > 64 * 1024 * 1024 {
            return Err("package sources exceed 64 MiB".into());
        }
        let label = format!("<{id}/{key}>");
        let index = self.visit(Path::new(&label), source, depth, None, Some(id))?;
        self.bundled.insert(pair, Some(index));
        Ok(index)
    }

    fn visit(
        &mut self,
        path: &Path,
        text: String,
        depth: usize,
        standard: Option<String>,
        owner: Option<&str>,
    ) -> Result<usize, String> {
        let label = path.display().to_string();
        self.size += text.len() as u64 + 1;
        if self.size > u32::MAX as u64 {
            return Err("Project exceeds the 4 GiB span limit".into());
        }
        let (mut imports, body) = Parser::new(Lexer::new(&text))
            .header()
            .map_err(|e| e.render(&label, &text))?;
        if depth == 0 && !imports.is_empty() {
            let parent = path
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            self.root = parent.canonicalize().map_err(|e| format!("{label}: {e}"))?;
            // A check from stdin may refer to a file that hasn't been saved yet.
            self.seen.insert(
                path.canonicalize()
                    .unwrap_or_else(|_| self.root.join(path.file_name().unwrap_or_default())),
                None,
            );
        }
        for import in &mut imports {
            let fail = |code, message: String| {
                Diagnostic::new(code, import.span, message).render(&label, &text)
            };
            if let Some(project) = self.project {
                if let Some((id, key)) = project
                    .resolve(owner, &import.path, &self.root)
                    .map_err(|e| fail("E4706", e.to_string()))?
                {
                    import.file = self
                        .package(&id, &key, depth + 1)
                        .map_err(|e| fail("E4706", e))?;
                    continue;
                }
            }
            let mut file = self.root.clone();
            for part in import.path.split('.') {
                file.push(part);
            }
            file.set_extension("tara");
            let missing = |e| {
                fail(
                    "E4701",
                    format!("cannot load '{}' at {}: {e}", import.path, file.display()),
                )
            };
            let explicit = import.path.strip_prefix("std.");
            if owner.is_some() || explicit.is_some() || !file.try_exists().map_err(missing)? {
                let module = explicit.unwrap_or(&import.path);
                if let Some(&id) = self.standard.get(module) {
                    import.file = id;
                    continue;
                }
                if let Some(source) = standard::source(module) {
                    if self.at_limit(depth) {
                        return Err(fail(
                            "E4702",
                            "project exceeds 64 levels or 1024 files".into(),
                        ));
                    }
                    let id = self.visit(
                        Path::new(&format!("<std.{module}>")),
                        source,
                        depth + 1,
                        Some(module.to_owned()),
                        None,
                    )?;
                    self.standard.insert(module.to_owned(), id);
                    import.file = id;
                    continue;
                }
            }
            if let Some(id) = owner {
                return Err(fail("E4701",format!("cannot load '{}' inside {id}. Check its local modules and direct dependencies",import.path)));
            }
            let target = file.canonicalize().map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    if let Some(name) = standard::suggestion(explicit.unwrap_or(&import.path)) {
                        let prefix = if explicit.is_some() { "std." } else { "" };
                        return fail(
                            "E4701",
                            format!(
                                "cannot load '{}'. Use '{prefix}{name}' for the standard module",
                                import.path
                            ),
                        );
                    }
                }
                missing(error)
            })?;
            if self.project.is_some_and(|p| p.contains_source(&target)) {
                return Err(fail(
                    "E4706",
                    "package internals are private. Import the installed package by name".into(),
                ));
            }
            if !target.starts_with(&self.root) || !target.is_file() {
                return Err(fail(
                    "E4701",
                    format!(
                        "'{}' must be a regular file inside the project",
                        import.path
                    ),
                ));
            }
            import.file = match self.seen.get(&target) {
                Some(Some(id)) => *id,
                Some(None) => {
                    return Err(fail(
                        "E4702",
                        format!("circular import of '{}'", import.path),
                    ))
                }
                None => {
                    if self.at_limit(depth) {
                        return Err(fail(
                            "E4702",
                            "project exceeds 64 levels or 1024 files".into(),
                        ));
                    }
                    self.seen.insert(target.clone(), None);
                    let source = fs::read_to_string(&target).map_err(missing)?;
                    let id = self.visit(&target, source, depth + 1, None, None)?;
                    self.seen.insert(target, Some(id));
                    id
                }
            };
        }
        let base = self
            .sources
            .0
            .last()
            .map_or(0, |f| f.base + f.text.len() as u32 + 1);
        for import in &mut imports {
            import.span.shift(base);
            for (_, _, span) in &mut import.members {
                span.shift(base);
            }
        }
        let id = self.sources.0.len();
        self.sources.0.push(File {
            standard,
            path: label,
            text,
            base,
            body,
            imports,
        });
        Ok(id)
    }
}
