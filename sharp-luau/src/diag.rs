//! Source positions and the problems reported against them.

use std::fmt::Write;

use crate::because::Reason;

/// A byte range in one source file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn to(self, other: Span) -> Span {
        Span { start: self.start, end: other.end.max(self.start) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// The code cannot run, or fails whenever this line is reached.
    Error,
    /// The code runs, but probably not as intended.
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    /// Stable name of the check, e.g. `UnusedLocal`.
    pub rule: &'static str,
    pub message: String,
    pub span: Span,
    /// Why it is so, from the first place to the last one. Most problems don't need that.
    pub because: Vec<Reason>,
}

/// Converts byte offsets to line and column numbers, both counted from 1.
#[derive(Clone, Debug)]
pub struct LineMap {
    starts: Vec<u32>,
}

impl LineMap {
    pub fn new(source: &[u8]) -> Self {
        let mut starts = vec![0];
        starts.extend(source.iter().enumerate().filter(|(_, b)| **b == b'\n').map(|(i, _)| i as u32 + 1));
        Self { starts }
    }

    pub fn line(&self, offset: u32) -> u32 {
        self.starts.partition_point(|start| *start <= offset) as u32
    }

    /// The text on a line, without the end of the line. Empty if there is no such line.
    pub fn text<'s>(&self, source: &'s str, line: u32) -> &'s str {
        let line = line.max(1) as usize;
        let Some(start) = self.starts.get(line - 1) else { return "" };
        let end = self.starts.get(line).map_or(source.len(), |next| *next as usize - 1);
        &source[*start as usize..end]
    }

    pub fn position(&self, offset: u32) -> (u32, u32) {
        let line = self.line(offset);
        (line, offset - self.starts[line as usize - 1] + 1)
    }
}

/// Formats a problem with the source line it is on and a marker under it.
pub fn render(file: &str, source: &[u8], lines: &LineMap, diagnostic: &Diagnostic) -> String {
    let (line, column) = lines.position(diagnostic.span.start);
    let label = match diagnostic.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    };
    let text = source.split(|b| *b == b'\n').nth(line as usize - 1).unwrap_or_default();
    let split = (column as usize - 1).min(text.len());
    // Only the surroundings of very long lines are shown.
    let shown = |bytes: &[u8]| String::from_utf8_lossy(bytes).replace(|c: char| c.is_control(), " ");
    let before = shown(&text[split.saturating_sub(100)..split]);
    let after = shown(&text[split..text.len().min(split + 100)]);
    let length = diagnostic.span.end.saturating_sub(diagnostic.span.start) as usize;
    let marked = &text[split..text.len().min(split + length)];
    let width = String::from_utf8_lossy(marked).chars().count().clamp(1, 100);
    let gutter = line.to_string().len();
    let mut out = String::new();
    let _ = writeln!(out, "{file}:{line}:{column}: {label}: {} [{}]", diagnostic.message, diagnostic.rule);
    let _ = writeln!(out, "{line} | {}", format!("{before}{after}").trim_end());
    let _ = writeln!(out, "{:gutter$} | {:indent$}{}", "", "", "^".repeat(width), indent = before.chars().count());
    out
}
