//! Naming diagnostics for Rust bindings, static variables, and fields.

use syn::Ident;
use syn::visit::{self, Visit};

/// Common shortened words to flag when they form an entire part of a name.
const ABBREVIATIONS: &[&str] = &[
    "addr", "arg", "args", "attr", "attrs", "buf", "cfg", "cmd", "config", "ctx", "dest", "dir", "dirs", "env", "err", "exp", "expr",
    "fmt", "id", "ident", "idx", "len", "msg", "msgs", "num", "param", "params", "pos", "prev", "req", "res", "resp", "src", "stmt",
    "stmts", "temp", "tmp", "val", "var", "vars",
];

/// A variable or field name that should be made more descriptive.
#[derive(Debug, PartialEq, Eq)]
pub struct NamingViolation {
    /// One-based source line of the identifier.
    pub line: usize,
    /// One-based character column of the identifier.
    pub column: usize,
    /// Explanation of the violation and how to address it.
    pub message: String,
}

/// Finds naming violations in source order using an already parsed Rust file.
pub(crate) fn check(syntax: &syn::File) -> Vec<NamingViolation> {
    let mut visitor = NamingVisitor { violations: Vec::new() };
    visitor.visit_file(syntax);
    visitor
        .violations
        .sort_unstable_by_key(|violation| (violation.line, violation.column));
    visitor.violations
}

/// Visits declarations without following references or expanding macros.
struct NamingVisitor {
    /// Diagnostics accumulated during traversal.
    violations: Vec<NamingViolation>,
}

impl NamingVisitor {
    /// Checks the identifier, preserving its full spelling for diagnostics.
    fn check_identifier(&mut self, identifier: &Ident, may_reference_item: bool) {
        let spelling = identifier.to_string();
        let name = spelling.strip_prefix("r#").unwrap_or(&spelling);

        // An unmodified pattern starting with an uppercase letter may refer to a constant or unit variant.
        if may_reference_item && name.starts_with(char::is_uppercase) {
            return;
        }

        let message = if name.starts_with('_') {
            format!("`{spelling}` starts with an underscore. Use a descriptive name starting with a letter.")
        } else if name.chars().count() == 1 {
            format!("`{spelling}` is a single-letter name. Use a descriptive name.")
        } else if let Some(word) = name
            .split('_')
            .find(|word| ABBREVIATIONS.iter().any(|abbreviation| word.eq_ignore_ascii_case(abbreviation)))
        {
            format!("`{spelling}` contains the abbreviation `{word}`. Spell out what it represents.")
        } else {
            return;
        };

        let location = identifier.span().start();
        self.violations.push(NamingViolation {
            line: location.line,
            column: location.column + 1,
            message,
        });
    }
}

impl<'syntax> Visit<'syntax> for NamingVisitor {
    /// Checks named bindings and continues into nested patterns.
    fn visit_pat_ident(&mut self, pattern: &'syntax syn::PatIdent) {
        let may_reference_item = pattern.by_ref.is_none() && pattern.mutability.is_none() && pattern.subpat.is_none();
        self.check_identifier(&pattern.ident, may_reference_item);
        visit::visit_pat_ident(self, pattern);
    }

    /// Checks named field declarations in structs, enums, and unions.
    fn visit_field(&mut self, field: &'syntax syn::Field) {
        if let Some(identifier) = &field.ident {
            self.check_identifier(identifier, false);
        }

        visit::visit_field(self, field);
    }

    /// Checks static variables declared in Rust source.
    fn visit_item_static(&mut self, variable: &'syntax syn::ItemStatic) {
        self.check_identifier(&variable.ident, false);
        visit::visit_item_static(self, variable);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses a Rust sample and returns its naming diagnostics.
    fn violations(source: &str) -> Vec<NamingViolation> {
        check(&syn::parse_file(source).unwrap())
    }

    #[test]
    fn visits_function_local_closure_loop_and_match_bindings() {
        let source = r"
fn example(req: u8) {
    let (index, v) = pair;
    let handler = |r#msg| r#msg;
    for [buf, _] in rows {
        match buf {
            Some(record @ Record { field: ref tmp }) => {}
            None => {}
        }
    }
    if let Some(ctx) = current {}
    while let Some(err) = pending {}
}
";
        let diagnostics = violations(source);
        let names = diagnostics
            .iter()
            .map(|violation| violation.message.split('`').nth(1).unwrap())
            .collect::<Vec<_>>();

        assert_eq!(names, ["req", "v", "r#msg", "buf", "tmp", "ctx", "err"]);
    }

    #[test]
    fn reports_names_in_snake_case_components_and_named_fields() {
        let source = r"
struct Record {
    _hidden_field: u8,
    request_msg: u8,
    v: u8,
    configuration: u8,
}
struct Tuple(u8);
enum Choice { Record { _field: u8 } }
union Storage { tmp: u8 }
";
        let diagnostics = violations(source);
        let messages = diagnostics.iter().map(|violation| violation.message.as_str()).collect::<Vec<_>>();

        assert_eq!(
            messages,
            [
                "`_hidden_field` starts with an underscore. Use a descriptive name starting with a letter.",
                "`request_msg` contains the abbreviation `msg`. Spell out what it represents.",
                "`v` is a single-letter name. Use a descriptive name.",
                "`_field` starts with an underscore. Use a descriptive name starting with a letter.",
                "`tmp` contains the abbreviation `tmp`. Spell out what it represents.",
            ]
        );
    }

    #[test]
    fn reports_character_positions_with_raw_names_unicode_bom_and_shebang() {
        let source = "\u{feff}#!/usr/bin/env cargo\r\nfn test(é: usize, r#_name: usize) {}";

        assert_eq!(
            violations(source),
            [
                NamingViolation {
                    line: 2,
                    column: 9,
                    message: "`é` is a single-letter name. Use a descriptive name.".to_owned(),
                },
                NamingViolation {
                    line: 2,
                    column: 19,
                    message: "`r#_name` starts with an underscore. Use a descriptive name starting with a letter.".to_owned(),
                },
            ]
        );
    }

    #[test]
    fn accepts_complete_words_wildcards_item_names_and_references() {
        let source = r#"
use external::Flag::Q;
const X: u8 = 1;
struct T(u8);
impl T {
    fn f(&self, _: u8) {
        // let x = 0;
        let message = "let _hidden = 0;";
        let request = self.ctx(message);
        let configuration = Config { cfg: request };
        let Foreign { cfg: settings } = configuration;
        consume(settings, X);
        inspect!(let ctx = settings;);
        match flag { Q => {}, Flag::R => {}, _ => {} }
    }
}
"#;

        assert_eq!(violations(source), []);
    }

    #[test]
    fn checks_unambiguously_bound_uppercase_names() {
        let source = "fn example(mut Q: u8) { match sample { M @ 0 => (), _ => () } }";
        let diagnostics = violations(source);
        let messages = diagnostics.iter().map(|violation| violation.message.as_str()).collect::<Vec<_>>();

        assert_eq!(
            messages,
            [
                "`Q` is a single-letter name. Use a descriptive name.",
                "`M` is a single-letter name. Use a descriptive name.",
            ]
        );
    }

    #[test]
    fn checks_static_variables_with_rust_declarations() {
        let source = r#"
static REQUEST_MSG: &str = "hello";
unsafe extern "C" { static C: u8; }
fn example() { static X: u8 = 1; }
"#;
        let diagnostics = violations(source);
        let messages = diagnostics.iter().map(|violation| violation.message.as_str()).collect::<Vec<_>>();

        assert_eq!(
            messages,
            [
                "`REQUEST_MSG` contains the abbreviation `MSG`. Spell out what it represents.",
                "`X` is a single-letter name. Use a descriptive name.",
            ]
        );
    }
}
