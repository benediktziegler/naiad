//! Printing diagnostics: for people, as JSON lines, or as GitHub Actions annotations.

use clap::ValueEnum;
use naiad::{Diagnostic, Severity};
use serde_json::json;

use crate::position::{LineIndex, Unit};

/// How `naiad check` prints what it finds.
#[derive(Clone, Copy, PartialEq, Eq, Debug, ValueEnum)]
pub enum OutputFormat {
    /// `file:line:column: error[CODE]: message`.
    Human,
    /// One JSON object per finding and line.
    Json,
    /// GitHub Actions workflow commands, which annotate the files of a pull request.
    Github,
}

fn severity(d: &Diagnostic) -> &'static str {
    match d.severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
    }
}

/// `name:line:column: error[CODE]: message`, with a 1-based line and column in characters.
///
/// `index` is the source's line index, made once for all of a source's diagnostics.
pub(crate) fn human(name: &str, index: &LineIndex<'_>, d: &Diagnostic) -> String {
    let at = index.position(d.range.start, Unit::Chars);
    format!(
        "{name}:{}:{}: {}[{}]: {}",
        at.line + 1,
        at.column + 1,
        severity(d),
        d.code,
        d.message
    )
}

/// One finding in `format`, in the source `index` indexes. `diagram` is its diagram's index
/// in a documentation file.
pub(crate) fn finding(
    format: OutputFormat,
    name: &str,
    index: &LineIndex<'_>,
    d: &Diagnostic,
    diagram: Option<usize>,
) -> String {
    let start = index.position(d.range.start, Unit::Chars);
    let end = index.position(d.range.end.max(d.range.start), Unit::Chars);
    match format {
        OutputFormat::Human => human(name, index, d),
        OutputFormat::Json => {
            let mut v = json!({
                "file": name,
                "code": d.code,
                "message": d.message,
                "severity": severity(d),
                "range": {"start": d.range.start, "end": d.range.end},
                "start": {"line": start.line + 1, "column": start.column + 1},
                "end": {"line": end.line + 1, "column": end.column + 1},
            });
            if let Some(i) = diagram {
                v["diagram"] = i.into();
            }
            v.to_string()
        }
        OutputFormat::Github => {
            format!(
                "::{} file={},line={},col={},endLine={},endColumn={},title={}::{}",
                severity(d),
                escape_property(name),
                start.line + 1,
                start.column + 1,
                end.line + 1,
                end.column + 1,
                escape_property(&d.code),
                escape_data(&d.message)
            )
        }
    }
}

/// A warning about the options, which has no place in any file.
pub fn option_warning(format: OutputFormat, d: &Diagnostic) -> String {
    match format {
        OutputFormat::Human => format!("<options>: warning[{}]: {}", d.code, d.message),
        OutputFormat::Json => json!({
            "file": null,
            "code": d.code,
            "message": d.message,
            "severity": severity(d),
        })
        .to_string(),
        OutputFormat::Github => format!(
            "::warning title={}::{}",
            escape_property(&d.code),
            escape_data(&d.message)
        ),
    }
}

/// A file that could not be read.
pub fn unreadable(format: OutputFormat, name: &str, error: &std::io::Error) -> String {
    let message = format!("cannot read {name}: {error}");
    match format {
        OutputFormat::Human => format!("error: {message}"),
        OutputFormat::Json => json!({
            "file": name,
            "code": "FILE_UNREADABLE",
            "message": message,
            "severity": "error",
        })
        .to_string(),
        OutputFormat::Github => format!(
            "::error file={},title=FILE_UNREADABLE::{}",
            escape_property(name),
            escape_data(&message)
        ),
    }
}

/// Escapes a workflow command's message.
fn escape_data(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '%' => out.push_str("%25"),
            '\r' => out.push_str("%0D"),
            '\n' => out.push_str("%0A"),
            c => out.push(c),
        }
    }
    out
}

/// Escapes a workflow command's property value.
fn escape_property(s: &str) -> String {
    let mut out = String::new();
    for c in escape_data(s).chars() {
        match c {
            ':' => out.push_str("%3A"),
            ',' => out.push_str("%2C"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use naiad::Range;

    #[test]
    fn prints_each_format() {
        let src = LineIndex::new("pie\n  😀 x\n");
        let src = &src;
        let d = Diagnostic::error("UNEXPECTED", "Bad, really: 100%", Range::new(10, 11));
        assert_eq!(
            finding(OutputFormat::Human, "a.md", src, &d, None),
            "a.md:2:4: error[UNEXPECTED]: Bad, really: 100%"
        );
        let json: serde_json::Value =
            serde_json::from_str(&finding(OutputFormat::Json, "a.md", src, &d, Some(2))).unwrap();
        assert_eq!(json["start"], json!({"line": 2, "column": 4}));
        assert_eq!(json["end"], json!({"line": 2, "column": 5}));
        assert_eq!(json["diagram"], 2);
        assert_eq!(
            finding(OutputFormat::Github, "a,b.md", src, &d, None),
            "::error file=a%2Cb.md,line=2,col=4,endLine=2,endColumn=5,title=UNEXPECTED::Bad, really: 100%25"
        );
    }
}
