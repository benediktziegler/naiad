// Ported from @mermaid-js/diagram-agentflow 13.0.0-alpha.1, `src/parser/shapes.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Agentflow's shape vocabulary, from v12's `agentflow/shapes.ts` and the shape names v12.2
//! accepts in `@{ shape }`. A vertex's type resolves through [`resolve_shape`]; the resolved
//! name gives its kind ([`vertex_kind`]) and the shape it is drawn with ([`drawn_shape`]).

/// v0.8.1's aliases.
pub fn resolve_shape(shape: &str) -> &str {
    match shape {
        "task" => "roundedRect",
        "tool" => "subroutine",
        "input" | "lean_right" => "lean-right",
        "decision" => "diamond",
        "refdoc" => "lin-doc",
        "action" => "hexagon",
        "round" => "rect",
        s => s,
    }
}

const REMOVED_SHAPES: &[&str] = &[
    "doc",
    "stadium",
    "terminal",
    "circle",
    "trapezoid",
    "inv_trapezoid",
    "inv-trapezoid",
    "doublecircle",
    "double-circle",
    "typeDeclaration",
    "procs",
    "lean_left",
    "lean-left",
    "in-out",
    "cylinder",
    "ellipse",
    "odd",
    "tag-rect",
    "tagged-rectangle",
    "delay",
    "half-rounded-rectangle",
    "lin-rect",
    "lined-rectangle",
    "win-pane",
    "window-pane",
    "curv-trap",
    "curved-trapezoid",
];

/// The shape each allowed resolved name is drawn with (v12's `ALLOWED_SHAPES`).
fn allowed(name: &str) -> Option<&'static str> {
    Some(match name {
        "roundedRect" => "rounded",
        "subroutine" | "subprocess" | "subproc" | "framed-rectangle" => "fr-rect",
        "lean-right" => "lean-r",
        "diamond" => "diam",
        "lin-doc" | "lined-document" => "lin-doc",
        "hexagon" | "hex" => "hex",
        _ => return None,
    })
}

fn kind_of(drawn: &str) -> &'static str {
    match drawn {
        "fr-rect" => "tool",
        "lean-r" => "input",
        "diam" => "decision",
        "lin-doc" => "refdoc",
        "hex" => "action",
        _ => "task",
    }
}

/// v12 `deriveVertexKind`.
pub fn vertex_kind(ty: Option<&str>) -> &'static str {
    kind_of(ty.map(resolve_shape).and_then(allowed).unwrap_or("rounded"))
}

/// What a vertex's type is drawn as.
pub struct Drawn {
    /// The drawn shape.
    pub shape: &'static str,
    /// The resolved name.
    pub name: String,
    /// `removed` or `unsupported`.
    pub problem: Option<&'static str>,
}

/// v12 `getTypeFromVertex`, then `normaliseNodeShapes`.
pub fn drawn_shape(ty: Option<&str>) -> Drawn {
    let resolved = ty.map(resolve_shape);
    let name = match resolved {
        None | Some("square") => "squareRect",
        Some(s) => s,
    };
    if name == "squareRect" || name == "rect" {
        return Drawn {
            shape: "rounded",
            name: name.into(),
            problem: None,
        };
    }
    if REMOVED_SHAPES.contains(&name) {
        return Drawn {
            shape: "rounded",
            name: name.into(),
            problem: Some("removed"),
        };
    }
    match allowed(name) {
        Some(shape) => Drawn {
            shape,
            name: name.into(),
            problem: None,
        },
        None => Drawn {
            shape: "rounded",
            name: name.into(),
            problem: Some("unsupported"),
        },
    }
}

const SHAPE_NAMES: &str = "rect proc process rectangle squareRect note rounded event roundedRect state stadium \
terminal pill fr-rect subprocess subproc framed-rectangle subroutine cyl db database \
cylinder circle circ diam decision diamond question hex hexagon prepare lean-r lean-right \
in-out lean_right lean-l lean-left out-in lean_left trap-b priority trapezoid-bottom \
trapezoid trap-t manual trapezoid-top inv-trapezoid inv_trapezoid dbl-circ double-circle \
doublecircle notch-rect card notched-rectangle lin-rect lined-rectangle lined-process \
lin-proc shaded-process sm-circ start small-circle stateStart fr-circ stop framed-circle \
stateEnd fork join forkJoin hourglass collate brace comment brace-l bolt com-link \
lightning-bolt doc document delay half-rounded-rectangle h-cyl das horizontal-cylinder \
lin-cyl disk lined-cylinder curv-trap curved-trapezoid display div-rect div-proc \
divided-rectangle divided-process tri extract triangle win-pane internal-storage \
window-pane f-circ junction filled-circle notch-pent loop-limit notched-pentagon flip-tri \
manual-file flipped-triangle sl-rect manual-input sloped-rectangle docs documents st-doc \
stacked-document st-rect procs processes stacked-rectangle bow-rect stored-data \
bow-tie-rectangle cross-circ summary crossed-circle tag-doc tagged-document tag-rect \
tagged-rectangle tag-proc tagged-process flag paper-tape odd rect_left_inv_arrow lin-doc \
lined-document datastore data-store folder directory bucket console browser person bang \
cloud text brace-r braces choice composite rectWithTitle labelRect block_arrow \
collapsedGroup iconSquare iconCircle icon iconRounded imageSquare anchor kanbanItem \
mindmapCircle defaultMindmapNode classBox erBox requirementBox usecaseActor \
usecaseActorHollow usecaseActorAwesome usecaseActorIcon usecaseBusiness usecaseEllipse \
usecaseJsonTable bpmn-start bpmn-intermediate bpmn-boundary bpmn-end bpmn-gateway \
bpmn-activity bpmn-data bpmn-data-store bpmn-annotation";

/// Whether v12's `isValidShape` knows the resolved name `name`.
pub fn is_valid_shape(name: &str) -> bool {
    !name.is_empty() && SHAPE_NAMES.split(' ').any(|s| s == name)
}

/// The id v12 reserves for its connectors pseudo-flow.
pub const RESERVED_ID: &str = "connectors";
