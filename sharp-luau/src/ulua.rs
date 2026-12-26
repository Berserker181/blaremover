//! A second opinion on scripts that our own parser can't read, from the parser of Ulua
//! (https://github.com/webc-site/ulua), a Rust port of Roblox's own Luau.
//!
//! Only with the feature `ulua`. It changes two things:
//! - A script is called broken only if both parsers refuse it, so new syntax that ours doesn't know yet gives no
//!   false alarm once Ulua knows it.
//! - A mistake is described in the words that Studio uses.
//!
//! Ulua is not asked about scripts that our parser can read, so they cost no extra time, and syntax that only
//! Ulua doesn't know does no harm.
//!
//! Version 0.1.7 doesn't know `if local`, `while local` and `export local` yet, which ours reads. `node tests/run.mjs ulua`
//! compares both with official Luau, and docs/design.md has the results.
//!
//! Only its parser is used. Its type checker is left out on purpose: version 0.1.7 crashes on some valid
//! scripts, and such a crash would end the whole program.

use std::panic::{catch_unwind, AssertUnwindSafe};

use ulua_ast::records::allocator::Allocator;
use ulua_ast::records::ast_name_table::AstNameTable;
use ulua_ast::records::parse_options::ParseOptions;
use ulua_ast::records::parser::Parser;

use crate::diag::{Diagnostic, LineMap};

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Answer {
    Readable,
    /// The first mistake, on a line counted from 1.
    Mistake {
        line: u32,
        message: String,
    },
    /// Ulua takes only text, while a script can hold any bytes. It could also fail itself.
    Unknown,
}

pub fn ask(source: &[u8]) -> Answer {
    let Ok(source) = std::str::from_utf8(source) else { return Answer::Unknown };
    let read = || {
        // Both are pointed to by what the parser builds, so they must not move.
        let mut allocator = Box::new(Allocator::new());
        let mut names = Box::new(AstNameTable::new(&mut allocator));
        let result = Parser::parse(source, &mut names, &mut allocator, ParseOptions::default());
        result.errors.first().map_or(Answer::Readable, |error| Answer::Mistake {
            line: error.get_location().begin.line + 1,
            message: error.what().to_string(),
        })
    };
    // A mistake inside Ulua must not stop the check.
    catch_unwind(AssertUnwindSafe(read)).unwrap_or(Answer::Unknown)
}

/// The mistakes in a script that our parser can't read, after asking Ulua.
pub fn second_opinion(source: &[u8], errors: Vec<Diagnostic>) -> Vec<Diagnostic> {
    // Studio refuses these scripts when it compiles them, and Ulua's parser says nothing about that.
    let limit = |error: &Diagnostic| {
        ["Out of local registers", "Exceeded allowed recursion depth"]
            .iter()
            .any(|text| error.message.starts_with(text))
    };
    if errors.iter().any(limit) {
        return errors;
    }
    decide(source, errors, ask(source))
}

fn decide(source: &[u8], mut errors: Vec<Diagnostic>, answer: Answer) -> Vec<Diagnostic> {
    match answer {
        Answer::Readable => errors.clear(),
        Answer::Mistake { line, message } => {
            // On another line it may only be syntax that Ulua doesn't know yet.
            if let Some(first) = errors.first_mut().filter(|e| LineMap::new(source).line(e.span.start) == line) {
                first.message = message;
            }
        }
        Answer::Unknown => {}
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diag::{Severity, Span};

    /// `decide` for a mistake that our parser found on line 2.
    fn decided(answer: Answer) -> Vec<String> {
        let span = Span { start: 6, end: 7 };
        let error =
            Diagnostic { severity: Severity::Error, rule: "Syntax", message: "ours".into(), span, because: Vec::new() };
        decide(b"a = 1\nb c", vec![error], answer).into_iter().map(|error| error.message).collect()
    }

    #[test]
    fn a_script_is_broken_only_if_both_refuse_it() {
        assert!(decided(Answer::Readable).is_empty());
        assert_eq!(decided(Answer::Unknown), ["ours"]);
        assert_eq!(decided(Answer::Mistake { line: 2, message: "theirs".into() }), ["theirs"]);
        assert_eq!(decided(Answer::Mistake { line: 1, message: "theirs".into() }), ["ours"]);
    }
}
