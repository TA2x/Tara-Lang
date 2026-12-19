//! Half-open UTF-8 byte ranges. Convert to source coordinates only on error.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn shift(&mut self, base: u32) {
        self.start += base;
        self.end += base;
    }
}

#[derive(Debug)]
pub struct Diagnostic {
    pub code: &'static str,
    pub span: Span,
    pub message: String,
    previous: Option<Span>,
}

impl Diagnostic {
    pub fn new(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            span,
            message: message.into(),
            previous: None,
        }
    }

    pub fn related(mut self, previous: Span) -> Self {
        self.previous = Some(previous);
        self
    }

    pub fn report(&self, sources: &crate::project::Sources) -> String {
        let (path, source, span) = sources.locate(self.span);
        let mut local = Diagnostic::new(self.code, span, &self.message);
        if let Some(prev) = self.previous {
            let (other, _, at) = sources.locate(prev);
            if path == other {
                local.previous = Some(at);
            }
        }
        local.render(path, source)
    }

    pub fn render(&self, path: &str, source: &str) -> String {
        let start = self.span.start as usize;
        let before = &source[..start];
        let line = before.bytes().filter(|&c| c == b'\n').count() + 1;
        let prefix = before.rsplit('\n').next().unwrap();
        let column = prefix.chars().count() + 1;
        let text = source[start - prefix.len()..]
            .split('\n')
            .next()
            .unwrap()
            .trim_end_matches('\r');
        let marked = source[start..self.span.end as usize]
            .split('\n')
            .next()
            .unwrap();
        let indent: String = prefix
            .chars()
            .map(|c| if c == '\t' { '\t' } else { ' ' })
            .collect();
        let width = marked.chars().count().max(1);
        let stage = match self.code {
            "E1001" => "ParseError",
            "E2001" | "E2002" | "E2003" => "ResolutionError",
            "E3001" => "RuntimeError",
            code if code.starts_with("E47") => "ImportError",
            "E4101" | "E4102" => "OwnershipError",
            code if code.starts_with("E4") => "TypeError",
            _ => "Error",
        };
        let mut rendered =
            format!(
            "{path}:{line}:{column}: {} [{stage} line {line}, col {column}] {}\n{text}\n{indent}{}",
            self.code, self.message, "^".repeat(width));
        if let Some(previous) = self.previous {
            let prefix = &source[..previous.start as usize];
            let row = prefix.bytes().filter(|&c| c == b'\n').count() + 1;
            let col = prefix.rsplit('\n').next().unwrap().chars().count() + 1;
            rendered.push_str(&format!("\n{path}:{row}:{col}: previous declaration"));
        }
        rendered
    }
}
