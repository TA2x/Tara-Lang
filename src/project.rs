//! Load local modules once, in dependency order. Spans use one virtual byte
//! range per file, with a spare byte for EOF. The source text stays separate.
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
        let mut loader = Loader::default();
        loader.visit(Path::new(path), text, 0)?;
        Ok(loader.sources)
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
struct Loader {
    root: PathBuf,
    // None means this path is still on the active import chain.
    seen: HashMap<PathBuf, Option<usize>>,
    sources: Sources,
    size: u64,
}

impl Loader {
    fn visit(&mut self, path: &Path, text: String, depth: usize) -> Result<usize, String> {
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
            let target = file.canonicalize().map_err(missing)?;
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
                    if depth >= 63 || self.seen.len() >= 1024 {
                        return Err(fail(
                            "E4702",
                            "project exceeds 64 levels or 1024 files".into(),
                        ));
                    }
                    self.seen.insert(target.clone(), None);
                    let source = fs::read_to_string(&target).map_err(missing)?;
                    let id = self.visit(&target, source, depth + 1)?;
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
            path: label,
            text,
            base,
            body,
            imports,
        });
        Ok(id)
    }
}
