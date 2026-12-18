use std::fmt;

use crate::lexer::token::Span;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticError {
    pub filename: String,
    pub message: String,
    pub span: Span,
    pub source_line: Option<String>,
    caret_prefix: Option<String>,
    underline_width: usize,
}

impl SemanticError {
    pub(crate) fn new(
        filename: &str,
        source: Option<&str>,
        span: Span,
        message: impl Into<String>,
    ) -> Self {
        let excerpt = source.map(|source| source_excerpt(source, span));
        let (source_line, caret_prefix, underline_width) = excerpt
            .map(|(line, prefix, width)| (Some(line), Some(prefix), width))
            .unwrap_or((None, None, 1));
        Self {
            filename: filename.to_owned(),
            message: message.into(),
            span,
            source_line,
            caret_prefix,
            underline_width,
        }
    }
}

impl fmt::Display for SemanticError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let line_width = self.span.start.line.to_string().len().max(1);
        writeln!(f, "error: {}", self.message)?;
        writeln!(
            f,
            "  --> {}:{}:{}",
            self.filename, self.span.start.line, self.span.start.column
        )?;
        if let (Some(line), Some(prefix)) = (&self.source_line, &self.caret_prefix) {
            writeln!(f, "{:>width$} |", "", width = line_width + 1)?;
            writeln!(
                f,
                "{:>width$} | {line}",
                self.span.start.line,
                width = line_width + 1
            )?;
            write!(f, "{:>width$} | {}", "", prefix, width = line_width + 1)?;
            for _ in 0..self.underline_width {
                f.write_str("^")?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for SemanticError {}

fn source_excerpt(source: &str, span: Span) -> (String, String, usize) {
    let mut start = span.start.offset.min(source.len());
    while !source.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = span.end.offset.min(source.len());
    while end > start && !source.is_char_boundary(end) {
        end -= 1;
    }
    let before = &source[..start];
    let line_start = before
        .char_indices()
        .filter(|(_, ch)| matches!(*ch, '\n' | '\r'))
        .map(|(i, ch)| i + ch.len_utf8())
        .last()
        .unwrap_or(0);
    let tail = &source[start..];
    let line_end = tail
        .char_indices()
        .find(|(_, ch)| matches!(*ch, '\n' | '\r'))
        .map_or(source.len(), |(i, _)| start + i);
    let start = start.max(line_start);
    let end = end.min(line_end);
    let line = source[line_start..line_end].to_owned();
    let prefix = source[line_start..start]
        .chars()
        .map(|ch| if ch == '\t' { '\t' } else { ' ' })
        .collect();
    let width = source[start..end].chars().count().max(1);
    (line, prefix, width)
}
