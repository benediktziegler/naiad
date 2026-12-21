// Ported from mermaid 13.0.0-beta.5, `dist/generated/detectors.gen.js` and the `detect`
// method of `dist/registry.js`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Diagram type detection: upstream's first-party detectors, in v12's detection order.

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space};

/// A diagram type upstream Mermaid detects, whether or not it has a v13 renderer.
#[derive(Debug, Clone, Copy)]
#[non_exhaustive]
pub struct Diagram {
    /// What [`detect`](crate::detect) returns and errors name: upstream's plugin id for the
    /// types Mermaid v13 renders (`flowchart`, `class`, `quadrantChart`, …), else upstream's
    /// type name (`gantt`, `gitGraph`, `c4`, …).
    pub id: &'static str,
    /// Whether naiad draws it as Mermaid v13 does (ported from v13, byte for byte). False
    /// for the types naiad draws from Mermaid 12 (experimental) or not at all, including
    /// those Mermaid v13 ships since `13.0.0-alpha.2` that naiad has not ported from v13 yet.
    pub in_mermaid_v13: bool,
    section: &'static str,
    matches: fn(&str) -> bool,
}

impl Diagram {
    /// Its config section (upstream's plugin `configSection`): the id, but `wardley-beta` for
    /// wardley maps. Front matter, `%%{init}%%` and a section's `theme` are read from it.
    pub fn config_section(&self) -> &'static str {
        self.section
    }

    /// Whether this build of naiad renders it (its cargo feature is on).
    pub fn supported(&self) -> bool {
        crate::renderer(self.id).is_some()
    }
}

const fn v13(id: &'static str, matches: fn(&str) -> bool) -> Diagram {
    v13_in(id, id, matches)
}

/// A v13 type whose config section is not its id.
const fn v13_in(id: &'static str, section: &'static str, matches: fn(&str) -> bool) -> Diagram {
    Diagram {
        id,
        in_mermaid_v13: true,
        section,
        matches,
    }
}

/// `body` starts with `word`.
fn starts(body: &str, word: &str) -> bool {
    body.starts_with(word)
}

/// `body` starts with `word`, ignoring ASCII case (a regex with the `i` flag).
fn starts_ci(body: &str, word: &str) -> bool {
    body.get(..word.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(word))
}

/// `body` starts with `word` followed by a word boundary (`\b`).
fn starts_word(body: &str, word: &str, ci: bool) -> bool {
    let head = if ci {
        starts_ci(body, word)
    } else {
        starts(body, word)
    };
    head && !body[word.len()..]
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `word`, optionally followed by `-beta`, then not by a word character or `-`
/// (`/^word(?:-beta)?(?![\w-])/`).
fn beta_word(body: &str, word: &str) -> bool {
    let Some(rest) = body.strip_prefix(word) else {
        return false;
    };
    let rest = rest.strip_prefix("-beta").unwrap_or(rest);
    !rest
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `architecture`, with the directives inside the keyword cut out, as upstream's detector
/// reads the text (`archi%%{init: {}}%%tecture-beta` is an architecture diagram).
fn architecture(body: &str) -> bool {
    without_directives(body, "architecture".len()).starts_with("architecture")
}

/// The first `n` bytes or more of `body` with its directives cut out.
fn without_directives(body: &str, n: usize) -> String {
    let mut text = String::new();
    let mut rest = body;
    while text.len() < n {
        if rest.starts_with("%%{")
            && let Some(end) = rest[3..].find("}%%")
        {
            rest = &rest[3 + end + 3..];
            continue;
        }
        let Some(c) = rest.chars().next() else { break };
        text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    text
}

/// `bare(?:-beta|(?![\w-]))` at the start of `body` (13.0.0, D946): the `-beta` header as before,
/// or the bare word at a boundary.
fn header(body: &str, bare: &str, ci: bool) -> bool {
    let starts_with = |t: &str, w: &str| {
        if ci {
            starts_ci(t, w)
        } else {
            t.starts_with(w)
        }
    };
    if starts_with(body, &format!("{bare}-beta")) {
        return true;
    }
    starts_with(body, bare)
        && !body[bare.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// A railroad notation's header, in either case, on the body as written or with its
/// directives cut out, as upstream's `detectRailroad` reads it (`matchesHeader`, D946): bare
/// `railroad` is not followed by `%%{`, so a directive inside a notation's header falls
/// through to the text with directives cut.
fn railroad(body: &str, bare: &str) -> bool {
    let matches = |t: &str| {
        header(t, bare, true)
            && !(bare == "railroad"
                && !starts_ci(t, "railroad-beta")
                && t[bare.len()..].starts_with("%%{"))
    };
    matches(body) || matches(&without_directives(body, bare.len() + "-beta".len() + 1))
}

/// Every diagram type upstream detects, in detection order: the first match wins.
///
/// The patterns are upstream's regular expressions, tested on the source from the diagram
/// keyword on, with white space skipped.
pub const DIAGRAMS: &[Diagram] = &[
    v13("flowchart", |b| starts(b, "flowchart-elk")),
    v13("mindmap", |b| starts(b, "mindmap")),
    v13("architecture", architecture),
    v13("agentflow", |b| {
        // `agentflow`, with `agentflow-beta` as its alias; a blank, `;` or the end must follow.
        let rest = b
            .strip_prefix("agentflow-beta")
            .or_else(|| b.strip_prefix("agentflow"));
        rest.is_some_and(|rest| {
            rest.is_empty()
                || rest
                    .chars()
                    .next()
                    .is_some_and(|c| c == ';' || c.is_whitespace())
        })
    }),
    v13("c4beta", |b| {
        starts(b, "c4-beta")
            && !b["c4-beta".len()..]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    }),
    v13("c4", |b| {
        [
            "C4Context",
            "C4Container",
            "C4Component",
            "C4Dynamic",
            "C4Deployment",
        ]
        .iter()
        .any(|w| starts_word(b, w, false))
    }),
    v13("kanban", |b| starts(b, "kanban")),
    v13("class", |b| starts(b, "classDiagram")),
    v13("er", |b| starts(b, "erDiagram")),
    v13("gantt", |b| starts(b, "gantt")),
    v13("info", |b| starts(b, "info")),
    v13("pie", |b| starts(b, "pie")),
    v13("requirement", |b| starts(b, "requirement")),
    v13("sequence", |b| starts(b, "sequenceDiagram")),
    // `^\s*swimlane(?:-beta\b|(?![\w-]))` (13.0.0).
    v13("swimlane", |b| {
        starts_word(b, "swimlane-beta", false)
            || header(b, "swimlane", false) && !b.starts_with("swimlane-beta")
    }),
    v13("flowchart", |b| {
        starts(b, "graph") || starts(b, "flowchart")
    }),
    v13("timeline", |b| starts(b, "timeline")),
    v13("gitGraph", |b| starts(b, "gitGraph")),
    v13("state", |b| starts(b, "stateDiagram")),
    v13("journey", |b| starts(b, "journey")),
    v13("quadrantChart", |b| starts(b, "quadrantChart")),
    v13("sankey", |b| starts(b, "sankey")),
    v13("packet", |b| starts(b, "packet")),
    v13("xychart", |b| starts(b, "xychart")),
    v13("block", |b| starts(b, "block")),
    v13("eventmodeling", |b| starts(b, "eventmodeling")),
    v13("treeView", |b| header(b, "treeView", false)),
    v13("radar", |b| header(b, "radar", false)),
    v13("ishikawa", |b| {
        starts_word(b, "ishikawa", true) || starts_word(b, "ishikawa-beta", true)
    }),
    v13("treemap", |b| starts(b, "treemap")),
    v13_in("railroad", "railroad", |b| railroad(b, "railroad")),
    v13_in("railroadEbnf", "railroad", |b| railroad(b, "railroad-ebnf")),
    v13_in("railroadAbnf", "railroad", |b| railroad(b, "railroad-abnf")),
    v13_in("railroadPeg", "railroad", |b| railroad(b, "railroad-peg")),
    v13("venn", |b| header(b, "venn", false)),
    v13_in("wardley", "wardley-beta", |b| header(b, "wardley", true)),
    // `^\s*cynefin(?:-beta)?(?:[\s:]|$)` (13.0.0).
    v13("cynefin", |b| {
        b.strip_prefix("cynefin")
            .map(|r| r.strip_prefix("-beta").unwrap_or(r))
            .is_some_and(|rest| {
                rest.is_empty() || rest.starts_with(':') || rest.starts_with(is_space)
            })
    }),
    // `^\s*usecase(?:-beta)?(?:\s|$)` (13.0.0: a bare `usecase` too).
    v13("usecase", |b| {
        b.strip_prefix("usecase")
            .map(|rest| rest.strip_prefix("-beta").unwrap_or(rest))
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(is_space))
    }),
    // Upstream's `json` and `yaml` types, both drawn by the `json` plugin.
    v13("json", |b| beta_word(b, "json") || beta_word(b, "yaml")),
    // Upstream's `zenuml` type, last of all: `zenuml` as a whole word, with no `-beta`.
    v13("zenuml", |b| {
        b.strip_prefix("zenuml").is_some_and(|rest| {
            !rest
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        })
    }),
];

/// The diagram type of a preprocessed source.
pub(crate) fn detect_in(src: &str, pre: &Preprocessed) -> Option<&'static Diagram> {
    let body = src[diagram_start(src, pre)..].trim_start_matches(is_space);
    DIAGRAMS.iter().find(|d| (d.matches)(body))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(src: &str) -> Option<&'static str> {
        detect_in(src, &naiad_core::preprocess::preprocess(src)).map(|d| d.id)
    }

    #[test]
    fn detects_like_upstream() {
        assert_eq!(id("graph TD"), Some("flowchart"));
        assert_eq!(id("flowchart-elk TD"), Some("flowchart"));
        assert_eq!(id("---\ntitle: x\n---\n%% hi\n  pie"), Some("pie"));
        assert_eq!(id("gantt\n title x"), Some("gantt"));
        assert_eq!(id("information"), Some("info"));
        assert_eq!(id("quadrantChart"), Some("quadrantChart"));
        assert_eq!(id("ISHIKAWA"), Some("ishikawa"));
        assert_eq!(id("ishikawaX"), None);
        assert_eq!(id("cynefin-beta:"), Some("cynefin"));
        assert_eq!(id("cynefin-betaX"), None);
        assert_eq!(id("nope"), None);
        // Since 13.0.0-alpha.3 every c4 keyword is anchored and ends at a word boundary.
        assert_eq!(id("flowchart TD\n A[C4Container]"), Some("flowchart"));
        assert_eq!(id("C4Deployment"), Some("c4"));
        assert_eq!(id("C4Dynamics"), None);
        assert_eq!(id("architecture-beta"), Some("architecture"));
        assert_eq!(id("archi%%{init: {}}%%tecture-beta"), Some("architecture"));
        assert_eq!(id("archi tecture-beta"), None);
    }

    #[test]
    fn ids_name_one_type_each() {
        let v13: Vec<&str> = DIAGRAMS
            .iter()
            .filter(|d| d.in_mermaid_v13)
            .map(|d| d.id)
            .collect();
        for id in [
            "flowchart",
            "sequence",
            "class",
            "state",
            "er",
            "journey",
            "timeline",
            "quadrantChart",
            "pie",
            "info",
            "packet",
            "sankey",
            "cynefin",
            "radar",
            "mindmap",
            "treemap",
            "kanban",
            "gitGraph",
            "xychart",
            "venn",
            "gantt",
            "wardley",
            "json",
            "zenuml",
        ] {
            assert!(v13.contains(&id), "{id}");
        }
    }
}
