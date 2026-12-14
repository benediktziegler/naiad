//! The keywords that start a diagram, for completion and hover in the language server.
//!
//! Detection is `naiad::DIAGRAMS`'s job; this list only says what to offer when typing a
//! diagram's first word. A test checks that every keyword detects as its diagram id and that
//! every diagram type has a keyword.

/// A diagram keyword and the id `naiad::detect` gives a source that starts with it.
pub struct Keyword {
    /// What is typed.
    pub word: &'static str,
    /// The diagram id.
    pub id: &'static str,
    /// What it draws.
    pub doc: &'static str,
}

const fn k(word: &'static str, id: &'static str, doc: &'static str) -> Keyword {
    Keyword { word, id, doc }
}

/// Every diagram keyword, the common ones first.
pub const KEYWORDS: &[Keyword] = &[
    k(
        "flowchart",
        "flowchart",
        "A flowchart: nodes and the links between them.",
    ),
    k("graph", "flowchart", "A flowchart (the older keyword)."),
    k(
        "sequenceDiagram",
        "sequence",
        "A sequence diagram: participants and their messages.",
    ),
    k(
        "classDiagram",
        "class",
        "A class diagram: classes, members and relations.",
    ),
    k(
        "stateDiagram-v2",
        "state",
        "A state diagram: states and transitions.",
    ),
    k(
        "stateDiagram",
        "state",
        "A state diagram (the older keyword).",
    ),
    k("erDiagram", "er", "An entity relationship diagram."),
    k(
        "journey",
        "journey",
        "A user journey: sections of scored tasks.",
    ),
    k("gantt", "gantt", "A Gantt chart: tasks on a timeline."),
    k("pie", "pie", "A pie chart."),
    k(
        "quadrantChart",
        "quadrantChart",
        "A quadrant chart: points on two axes.",
    ),
    k(
        "requirementDiagram",
        "requirement",
        "A requirement diagram.",
    ),
    k(
        "gitGraph",
        "gitGraph",
        "A Git graph: commits, branches and merges.",
    ),
    k("C4Context", "c4", "A C4 system context diagram."),
    k("C4Container", "c4", "A C4 container diagram."),
    k("C4Component", "c4", "A C4 component diagram."),
    k("C4Dynamic", "c4", "A C4 dynamic diagram."),
    k("C4Deployment", "c4", "A C4 deployment diagram."),
    k(
        "c4-beta",
        "c4beta",
        "A C4 diagram in the newer notation: elements with bodies, arrows and styles.",
    ),
    k(
        "mindmap",
        "mindmap",
        "A mind map: an indented tree of ideas.",
    ),
    k(
        "timeline",
        "timeline",
        "A timeline: periods and their events.",
    ),
    k(
        "sankey",
        "sankey",
        "A Sankey diagram: flows between nodes, as CSV.",
    ),
    k(
        "sankey-beta",
        "sankey",
        "A Sankey diagram (the older keyword).",
    ),
    k(
        "xychart",
        "xychart",
        "An XY chart: bars and lines on two axes.",
    ),
    k(
        "xychart-beta",
        "xychart",
        "An XY chart (the older keyword).",
    ),
    k("block", "block", "A block diagram: blocks in columns."),
    k(
        "block-beta",
        "block",
        "A block diagram (the older keyword).",
    ),
    k(
        "packet",
        "packet",
        "A packet diagram: the fields of a network packet.",
    ),
    k(
        "packet-beta",
        "packet",
        "A packet diagram (the older keyword).",
    ),
    k("kanban", "kanban", "A Kanban board: columns of cards."),
    k(
        "architecture-beta",
        "architecture",
        "An architecture diagram: services and groups.",
    ),
    k(
        "radar-beta",
        "radar",
        "A radar chart: values on radial axes.",
    ),
    k(
        "treemap",
        "treemap",
        "A treemap: nested rectangles sized by value.",
    ),
    k("treemap-beta", "treemap", "A treemap (the older keyword)."),
    k(
        "venn-beta",
        "venn",
        "A Venn diagram: sets and their overlaps.",
    ),
    k("cynefin-beta", "cynefin", "A Cynefin framework diagram."),
    k("json", "json", "A JSON document drawn as linked boxes."),
    k("yaml", "json", "A YAML document drawn as linked boxes."),
    k(
        "zenuml",
        "zenuml",
        "A ZenUML sequence diagram: participants, calls, fragments and groups.",
    ),
    k(
        "ishikawa-beta",
        "ishikawa",
        "An Ishikawa (fishbone) diagram.",
    ),
    k(
        "wardley-beta",
        "wardley",
        "A Wardley map: components by value chain and evolution.",
    ),
    k("railroad-beta", "railroad", "A railroad (syntax) diagram."),
    k("usecase-beta", "usecase", "A use case diagram."),
    k("swimlane-beta", "swimlane", "A swimlane diagram."),
    k(
        "treeView-beta",
        "treeView",
        "A tree view: a folder-like hierarchy.",
    ),
    k("agentflow-beta", "agentflow", "An agent flow diagram."),
    k("eventmodeling", "eventmodeling", "An event model."),
    k("info", "info", "Shows the Mermaid version."),
];

/// The directions after `flowchart` and `graph`.
pub const DIRECTIONS: &[(&str, &str)] = &[
    ("TD", "Top down."),
    ("TB", "Top to bottom (the same as TD)."),
    ("BT", "Bottom to top."),
    ("LR", "Left to right."),
    ("RL", "Right to left."),
];

/// The keyword `word` is, if any.
pub fn find(word: &str) -> Option<&'static Keyword> {
    KEYWORDS.iter().find(|k| k.word == word)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_keyword_detects_as_its_diagram() {
        for k in KEYWORDS {
            assert_eq!(
                naiad::detect(&format!("{}\n", k.word)),
                Some(k.id),
                "{}",
                k.word
            );
        }
    }

    #[test]
    fn every_diagram_type_has_a_keyword() {
        // The ELK flowchart and the railroad grammar variants are spelled out in the
        // flowchart and railroad docs; the rest each need a keyword.
        for d in naiad::DIAGRAMS {
            if matches!(d.id, "railroadEbnf" | "railroadAbnf" | "railroadPeg") {
                continue;
            }
            assert!(
                KEYWORDS.iter().any(|k| k.id == d.id),
                "no keyword for {}",
                d.id
            );
        }
    }
}
