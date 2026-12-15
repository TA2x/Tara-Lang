//! Half-open UTF-8 byte ranges. Convert to source coordinates only on error.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

#[derive(Debug)]
pub struct Diagnostic {
    pub code: &'static str,
    pub span: Span,
    pub message: String,
}

impl Diagnostic {
    pub fn new(code: &'static str, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            span,
            message: message.into(),
        }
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
            "E3001" => "RuntimeError",
            _ => "Error",
        };
        format!(
            "{path}:{line}:{column}: {} [{stage} line {line}, col {column}] {}\n{text}\n{indent}{}",
            self.code,
            self.message,
            "^".repeat(width)
        )
    }
}
