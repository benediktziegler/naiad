//! Render [Mermaid](https://mermaid.js.org) v13 diagrams to SVG in pure Rust, without a
//! browser, a DOM or JavaScript.
//!
//! ```
//! # #[cfg(feature = "pie")] {
//! let svg = naiad::render("pie\n  \"Dogs\" : 386\n  \"Cats\" : 85", &naiad::Options::default())
//!     .expect("a valid pie chart");
//! assert!(svg.starts_with("<svg"));
//! # }
//! ```
//!
//! Each diagram type is a crate behind a cargo feature, so a build carries only the diagrams it
//! needs. This version reproduces `mermaid@13.0.0` ([`UPSTREAM_MERMAID_VERSION`]).
//!
//! naiad is a port of Mermaid, Copyright (c) 2014 - 2022 Knut Sveidqvist, MIT License. See
//! `THIRD_PARTY_NOTICES` at the repository root for Mermaid and the projects it builds on.

mod detect;
mod source_config;

use naiad_core::preprocess::{Preprocessed, diagram_start, is_space, preprocess};
use serde::{Deserialize, Serialize};

pub use detect::{DIAGRAMS, Diagram};
pub use naiad_core::ascii::{AsciiConfig, TextRendered};
pub use naiad_core::limits::{DEFAULT_LIMITS, Limit, LimitOptions, Limits};
pub use naiad_core::theme::{THEME_NAMES, ThemeConfig};
pub use naiad_core::{Diagnostic, Error, Range, Rendered, Severity, UPSTREAM_MERMAID_VERSION};
#[cfg(feature = "raster")]
pub use naiad_raster::{ImageFormat, MAX_PIXELS, MAX_SIDE, RasterConfig, RasterOptions};

/// Render options. Serializable, so bindings can pass them as JSON.
///
/// The fields depend on the cargo features (one config section per diagram) and grow with
/// every diagram, so the struct is `non_exhaustive`: start from [`Options::default`] and set
/// fields, or read JSON with [`Options::from_json`], which also notes unknown keys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[non_exhaustive]
pub struct Options {
    /// The render id: the prefix of element ids inside the SVG (`<id>-title`).
    pub id: String,
    /// Mermaid's root `fontSize` (default 16), kept as written. Upstream reads it only in
    /// timelines, where box heights scale with it; a value that is not a number of at least 0
    /// falls back to 16 with a `TIMELINE_CONFIG_IGNORED` warning. Text sizes come from the
    /// theme. `null` is unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_size: Option<serde_json::Value>,
    /// Mermaid's `theme`: one of [`THEME_NAMES`] (default `default`), or `auto`, the
    /// default theme with `dark` under `prefers-color-scheme: dark` (a scoped style sheet in
    /// the SVG). An unknown name falls back to the default with a `THEME_UNAVAILABLE` warning;
    /// a value that is not a string is ignored, as upstream ignores it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme: Option<serde_json::Value>,
    /// Mermaid's `themeVariables`: an object of theme variables (`primaryColor`, `pie1`,
    /// `fontSize`, `darkMode`, palettes such as `cScale` or `cScale3`, …) that override the
    /// theme's values; the colours derived from them follow. A value a variable does not
    /// allow is dropped with a `THEME_VARIABLE_DROPPED` warning, and unknown names are ignored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub theme_variables: Option<serde_json::Value>,
    /// Mermaid's root `fontFamily`: a string sets `themeVariables.fontFamily` unless that is
    /// set, as upstream reads it. Text is still measured with the embedded font tables.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_family: Option<serde_json::Value>,
    /// Mermaid's `layout`: the layout engine of graph diagrams (flowchart, class, state, er,
    /// mindmap, …). naiad has upstream's built-in ones, `layered` (also called `dagre`),
    /// `compass` and `swimlane`, and `grid` (rows and columns, as `@mermaid-js/layout-grid`
    /// has it: see [`grid`](Self::grid)), any of which a graph diagram may pick,
    /// naiad's own `pinned` (flowcharts, swimlanes and agentflows: nodes at their `@{ x, y }`,
    /// lines by their edge's `@{ from, to, via }`), and the `tree` mindmaps lay out with by
    /// default (also called `cose-bilkent`; `tidy-tree` warns `TIDY_TREE_NOT_INSTALLED`);
    /// any other name lays out with the diagram's default, with an `ELK_NOT_INSTALLED`
    /// warning for `elk` and `elk.*`, as Mermaid without `@mermaid-js/layout-elk`, or
    /// `LAYOUT_UNKNOWN`. `flowchart-elk` asks for `elk`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout: Option<serde_json::Value>,
    /// Mermaid's root `wrap`: `true` wraps sequence diagram labels, as `sequence.wrap` does.
    /// `%%{wrap}%%` sets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wrap: Option<serde_json::Value>,
    /// Mermaid's root `curve`: the edge curve of flowcharts, class, state, requirement, use
    /// case, agentflow and event modeling diagrams where neither an edge nor the diagram's own
    /// `curve` key sets one (`rounded`, `linear`, `step`, `basis`, …). An unknown name draws
    /// `rounded` with a `CURVE_UNKNOWN` warning.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<serde_json::Value>,
    /// Mermaid's root `markdownAlwaysOn` (default `false`): `true` reads every label as a
    /// markdown string, quoted or not. A diagram's section may set it too, which beats the
    /// root's. A value that is not a boolean is ignored.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markdown_always_on: Option<serde_json::Value>,
    /// Mermaid's root `lineHops` (default `false`): where two edge lines of a flowchart,
    /// class, state, ER diagram or mindmap cross on straight runs, the one that gives way
    /// draws a small arc (`true` or `"arc"`) or a break (`"gap"`). Read as JavaScript reads
    /// it: any other value that is not false, `0` or `""` draws arcs. Text output ignores it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_hops: Option<serde_json::Value>,
    /// Mermaid's `securityLevel`, an integrator key: `"strict"`, the default (links may use
    /// `http`, `https`, `mailto` or the `linkSchemes`, images `http`, `https` or raster data
    /// URLs), or `"stricter"` (relative links and images, and raster data URLs, only).
    /// `"loose"` acts as `"strict"`; v12's `antiscript` and `sandbox`, the retired
    /// `"default"`, and any other value, act as `"strict"` with a `SECURITY_LEVEL` warning. Refused URLs are dropped with `URL_REFUSED`. Diagram text
    /// cannot set it (`CONFIG_SECURE_KEY`). `null` is unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub security_level: Option<serde_json::Value>,
    /// Mermaid's `linkSchemes`, an integrator key: the lowercase URL schemes links may use
    /// besides relative ones, in place of `http`, `https` and `mailto` (images never take
    /// them). An array of strings; `null` is the default. Diagram text cannot set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_schemes: Option<Vec<String>>,
    /// Mermaid's `output`, an integrator key: `cssVariables: false` writes every theme
    /// colour, length, font and filter as its value instead of `var(--_alias)`, with no
    /// alias declarations on the root and no `auto` style sheet (`auto` draws light), for
    /// renderers without CSS custom properties. Diagram text cannot set it.
    #[serde(deserialize_with = "null_is_default")]
    pub output: OutputOptions,
    /// Icon packs (upstream's `registerIconPacks` with `@mermaid-js/plugin-icons` registered):
    /// `[{"name": "fa", "icons": <Iconify JSON>}]`. With them, label icons (`fa:fa-car`) are
    /// drawn as inline boxes and icon shapes (flowchart `@{ icon: … }`, architecture and
    /// mindmap icons) as glyphs; an icon no pack has is shown as written with one
    /// `ICON_NOT_RENDERED` naming it. An empty list turns the extension on with no packs.
    /// SVG and image output only. Diagram text cannot set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_packs: Option<naiad_core::icons::IconPackList>,
    /// v12's root `maxTextSize`, an integrator key: sets `limits.maxSourceLength` unless
    /// `limits` sets it (see [`Options::resolved_limits`]). Agentflow diagrams also read it, as
    /// upstream does: past it they are lexed without their comments.
    #[serde(
        deserialize_with = "naiad_core::limits::limit_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_text_size: Option<Limit>,
    /// v12's root `maxEdges`, an integrator key: sets `limits.maxEdges` unless `limits` sets
    /// it.
    #[serde(
        deserialize_with = "naiad_core::limits::limit_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_edges: Option<Limit>,
    /// Upstream's `limits` render option: `maxSourceLength` (default 50,000 UTF-16 code
    /// units of diagram text, `SOURCE_LIMIT`), `maxEdges` (5,000, `EDGE_LIMIT`), `maxNodes`
    /// (10,000, `NODE_LIMIT`), `maxDepth` (100, `DEPTH_LIMIT`), `maxOutputLength` (4,000,000
    /// UTF-16 code units of SVG or text, `OUTPUT_LIMIT`) and `maxLayoutWork` (1,500,000
    /// steps where a layout counts them, `LAYOUT_LIMIT`). Each wins over `maxTextSize` and
    /// `maxEdges`. Values are non-negative numbers; JSON has no `Infinity`, so `null` means
    /// no limit (upstream rejects `null`), and anything else fails to read. A breach fails the
    /// render with [`Error::Parse`] and the limit's diagnostic. Diagram text cannot set these
    /// keys (`CONFIG_SECURE_KEY`).
    #[serde(deserialize_with = "null_is_default")]
    pub limits: LimitOptions,
    /// The `ascii` config section, read by [`render_ascii`]: `charset` (`unicode` or `ascii`),
    /// `padding` (`compact` or `roomy`) and `maxWidth` (columns). SVG output ignores it.
    #[serde(deserialize_with = "null_is_default")]
    pub ascii: AsciiConfig,
    /// The `raster` section (naiad's own), read by [`render_image`]: `scale`, `width`,
    /// `background` and `quality`. SVG and text output ignore it.
    #[cfg(feature = "raster")]
    #[serde(deserialize_with = "null_is_default")]
    pub raster: RasterConfig,
    /// The `pie` config section.
    #[cfg(feature = "pie")]
    #[serde(deserialize_with = "null_is_default")]
    pub pie: naiad_pie::PieConfig,
    /// The `flowchart` config section.
    #[cfg(feature = "flowchart")]
    #[serde(deserialize_with = "null_is_default")]
    pub flowchart: naiad_flowchart::FlowchartConfig,
    /// The `sequence` config section.
    #[cfg(feature = "sequence")]
    #[serde(deserialize_with = "null_is_default")]
    pub sequence: naiad_sequence::SequenceConfig,
    /// The `class` config section.
    #[cfg(feature = "class")]
    #[serde(deserialize_with = "null_is_default")]
    pub class: naiad_class::ClassConfig,
    /// The `state` config section.
    #[cfg(feature = "state")]
    #[serde(deserialize_with = "null_is_default")]
    pub state: naiad_state::StateConfig,
    /// The `er` config section.
    #[cfg(feature = "er")]
    #[serde(deserialize_with = "null_is_default")]
    pub er: naiad_er::ErConfig,
    /// The `journey` config section.
    #[cfg(feature = "journey")]
    #[serde(deserialize_with = "null_is_default")]
    pub journey: naiad_journey::JourneyConfig,
    /// The `timeline` config section.
    #[cfg(feature = "timeline")]
    #[serde(deserialize_with = "null_is_default")]
    pub timeline: naiad_timeline::TimelineConfig,
    /// The `quadrantChart` config section.
    #[cfg(feature = "quadrant")]
    #[serde(rename = "quadrantChart", deserialize_with = "null_is_default")]
    pub quadrant_chart: naiad_quadrant::QuadrantChartConfig,
    /// The `packet` config section.
    #[cfg(feature = "packet")]
    #[serde(deserialize_with = "null_is_default")]
    pub packet: naiad_packet::PacketConfig,
    /// The `sankey` config section.
    #[cfg(feature = "sankey")]
    #[serde(deserialize_with = "null_is_default")]
    pub sankey: naiad_sankey::SankeyConfig,
    /// The `cynefin` config section.
    #[cfg(feature = "cynefin")]
    #[serde(deserialize_with = "null_is_default")]
    pub cynefin: naiad_cynefin::CynefinConfig,
    /// The `radar` config section.
    #[cfg(feature = "radar")]
    #[serde(deserialize_with = "null_is_default")]
    pub radar: naiad_radar::RadarConfig,
    /// The `mindmap` config section.
    #[cfg(feature = "mindmap")]
    #[serde(deserialize_with = "null_is_default")]
    pub mindmap: naiad_mindmap::MindmapConfig,
    /// The `gantt` config section.
    #[cfg(feature = "gantt")]
    #[serde(deserialize_with = "null_is_default")]
    pub gantt: naiad_gantt::GanttConfig,
    /// The `gitGraph` config section.
    #[cfg(feature = "gitgraph")]
    #[serde(rename = "gitGraph", deserialize_with = "null_is_default")]
    pub git_graph: naiad_gitgraph::GitGraphConfig,
    /// The `xyChart` config section.
    #[cfg(feature = "xychart")]
    #[serde(rename = "xyChart", deserialize_with = "null_is_default")]
    pub xy_chart: naiad_xychart::XyChartConfig,
    /// The `treemap` config section.
    #[cfg(feature = "treemap")]
    #[serde(deserialize_with = "null_is_default")]
    pub treemap: naiad_treemap::TreemapConfig,
    /// The `eventmodeling` config section.
    #[cfg(feature = "eventmodeling")]
    #[serde(deserialize_with = "null_is_default")]
    pub eventmodeling: naiad_eventmodeling::EventModelingConfig,
    /// The `treeView` config section.
    #[cfg(feature = "treeview")]
    #[serde(rename = "treeView", deserialize_with = "null_is_default")]
    pub tree_view: naiad_treeview::TreeViewConfig,
    /// The `c4` config section.
    #[cfg(feature = "c4")]
    #[serde(deserialize_with = "null_is_default")]
    pub c4: naiad_c4::C4Config,
    /// The `c4beta` config section (c4-beta diagrams).
    #[cfg(feature = "c4")]
    #[serde(deserialize_with = "null_is_default")]
    pub c4beta: naiad_c4::C4BetaConfig,
    /// The `architecture` config section.
    #[cfg(feature = "architecture")]
    #[serde(deserialize_with = "null_is_default")]
    pub architecture: naiad_architecture::ArchitectureConfig,
    /// The `requirement` config section. Requirement lines are drawn with `flowchart.curve`,
    /// as upstream draws them.
    #[cfg(feature = "requirement")]
    #[serde(deserialize_with = "null_is_default")]
    pub requirement: naiad_requirement::RequirementConfig,
    /// The `block` config section.
    #[cfg(feature = "block")]
    #[serde(deserialize_with = "null_is_default")]
    pub block: naiad_block::BlockConfig,
    /// The `kanban` config section.
    #[cfg(feature = "kanban")]
    #[serde(deserialize_with = "null_is_default")]
    pub kanban: naiad_kanban::KanbanConfig,
    /// The `ishikawa` config section.
    #[cfg(feature = "ishikawa")]
    #[serde(deserialize_with = "null_is_default")]
    pub ishikawa: naiad_ishikawa::IshikawaConfig,
    /// The `venn` config section.
    #[cfg(feature = "venn")]
    #[serde(deserialize_with = "null_is_default")]
    pub venn: naiad_venn::VennConfig,
    /// The `json` config section.
    #[cfg(feature = "json")]
    #[serde(deserialize_with = "null_is_default")]
    pub json: naiad_json::JsonConfig,
    /// The `zenuml` config section.
    #[cfg(feature = "zenuml")]
    #[serde(deserialize_with = "null_is_default")]
    pub zenuml: naiad_zenuml::ZenumlConfig,
    /// The `wardley-beta` config section.
    #[cfg(feature = "wardley")]
    #[serde(rename = "wardley-beta", deserialize_with = "null_is_default")]
    pub wardley: naiad_wardley::WardleyConfig,
    /// The `railroad` config section, which the railroad diagrams of every notation read.
    #[cfg(feature = "railroad")]
    #[serde(deserialize_with = "null_is_default")]
    pub railroad: naiad_railroad::RailroadConfig,
    /// The `usecase` config section.
    #[cfg(feature = "usecase")]
    #[serde(deserialize_with = "null_is_default")]
    pub usecase: naiad_usecase::UsecaseConfig,
    /// The `swimlane` config section: the `swimlane` layout engine's switches
    /// (`ignoreCrossLaneEdges`, `optimizeRanksByCrossings`, `automaticLaneOrdering`) and its
    /// `lineHops` (default `arc`), which any graph diagram laid out with `layout: swimlane`
    /// reads. `swimlane-beta` diagrams read `theme`, `useMaxWidth` and `look` here before the
    /// `flowchart` section.
    #[serde(deserialize_with = "null_is_default")]
    pub swimlane: naiad_core::layout::swimlane::SwimlaneSection,
    /// The `grid` config section of `layout: grid`: `placements` (a map of ids to
    /// `{ row, column, horizontalAlign, verticalAlign }`), `columns`, `rowGap`, `columnGap`,
    /// `cellGap`, `containerPadding`, `titleGap`, `horizontalAlign`, `verticalAlign`, `curve`,
    /// `edgeCornerRadius` and `lineHops` (default `arc`), as `@mermaid-js/layout-grid` reads it.
    #[serde(deserialize_with = "null_is_default")]
    pub grid: naiad_core::layout::grid::GridSection,
    /// The `agentflow` config section. Agentflow diagrams also read `padding`, `curve`,
    /// `inheritDir` and `subGraphTitleMargin` from the `flowchart` section, as upstream does.
    #[cfg(feature = "agentflow")]
    #[serde(deserialize_with = "null_is_default")]
    pub agentflow: naiad_agentflow::AgentflowSection,
    /// Keys [`Options::from_json`] did not know, as dotted paths (`pie.legendPositon`).
    #[serde(skip)]
    unknown_keys: Vec<String>,
    /// A section's `markdownAlwaysOn` (`flowchart.markdownAlwaysOn`), which beats the root's:
    /// the section structs have no field for it, so it is kept here by section name.
    #[serde(skip)]
    section_markdown: Vec<(String, serde_json::Value)>,
}

impl Options {
    /// Reads options from JSON, noting keys naiad does not know (a typo, or Mermaid config
    /// naiad has not ported). [`render_with_warnings`] reports each as an `OPTION_UNKNOWN`
    /// warning. Bindings read options with this.
    ///
    /// # Errors
    ///
    /// When `json` is not valid JSON or a known key has a value of the wrong type.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        let mut de = serde_json::Deserializer::from_str(json);
        let mut options = Self::from_deserializer(&mut de)?;
        de.end()?;
        if json.contains("markdownAlwaysOn") {
            let value: serde_json::Value = serde_json::from_str(json)?;
            options.keep_section_markdown(&value);
        }
        Ok(options)
    }

    /// [`Options::from_json`] for a JSON value that is already parsed.
    ///
    /// # Errors
    ///
    /// When a known key has a value of the wrong type.
    pub fn from_json_value(value: serde_json::Value) -> Result<Self, serde_json::Error> {
        let mut options = Self::from_deserializer(&value)?;
        options.keep_section_markdown(&value);
        Ok(options)
    }

    /// Reads options from any serde deserializer (a `JsValue`, an Erlang term, …), noting
    /// unknown keys as [`Options::from_json`] does.
    ///
    /// # Errors
    ///
    /// When a known key has a value of the wrong type.
    pub fn from_deserializer<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        let mut unknown = Vec::new();
        let mut options: Self = serde_ignored::deserialize(de, |path| unknown.push(dotted(&path)))?;
        options.unknown_keys = unknown;
        Ok(options)
    }

    /// Keeps a section's `markdownAlwaysOn` from `value` (the options as JSON), which no
    /// section struct has a field for, and drops it from the unknown keys.
    fn keep_section_markdown(&mut self, value: &serde_json::Value) {
        self.section_markdown = value
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(section, v)| {
                let v = v.as_object()?.get("markdownAlwaysOn")?;
                naiad_core::config::section_has_key(section, "markdownAlwaysOn")
                    .then(|| (section.clone(), v.clone()))
            })
            .collect();
        let kept = &self.section_markdown;
        self.unknown_keys.retain(|key| {
            !key.split_once('.').is_some_and(|(section, rest)| {
                rest == "markdownAlwaysOn" && kept.iter().any(|(s, _)| s == section)
            })
        });
    }

    /// Takes from `json_copy` (these options read from a JSON copy, as the bindings make one
    /// for a value JSON cannot carry whole) what only JSON shows: the unknown keys and a
    /// section's `markdownAlwaysOn`.
    #[doc(hidden)]
    pub fn adopt_json_copy(&mut self, json_copy: Options) {
        self.unknown_keys = json_copy.unknown_keys;
        self.section_markdown = json_copy.section_markdown;
    }

    /// The theme options of a render: `theme`, and `themeVariables` with the root
    /// `fontFamily` in it, as upstream's config merge reads them (`null` is unset, but a
    /// `themeVariables.fontFamily` of `null` still keeps the root `fontFamily` out).
    pub fn theme_config(&self) -> ThemeConfig {
        let vars = self.theme_variables.as_ref().and_then(|v| v.as_object());
        let mut variables: Option<serde_json::Map<String, serde_json::Value>> = vars.map(|vars| {
            vars.iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        });
        if let Some(serde_json::Value::String(family)) = &self.font_family
            && !vars.is_some_and(|v| v.contains_key("fontFamily"))
        {
            variables
                .get_or_insert_with(serde_json::Map::new)
                .insert("fontFamily".into(), family.as_str().into());
        }
        ThemeConfig {
            theme: self
                .theme
                .as_ref()
                .and_then(|t| t.as_str())
                .map(str::to_owned),
            variables,
            warnings: Vec::new(),
            literal: false,
            line_hops: naiad_core::svg::HopStyle::of(self.line_hops.as_ref()),
            engine: naiad_core::layout::GraphEngine::Layered,
            limits: self.resolved_limits(),
            security_level: self.security_level.clone(),
            link_schemes: self.link_schemes.clone(),
            text_output: false,
            no_css_variables: self.output.css_variables == Some(serde_json::Value::Bool(false)),
            markdown_always_on: self.markdown_always_on == Some(serde_json::Value::Bool(true)),
            curve: self
                .curve
                .as_ref()
                .and_then(|c| c.as_str())
                .map(str::to_owned),
            // Always the facade's, so that it can warn of the tags labels dropped.
            inline: Some(std::rc::Rc::new(self.icon_packs.clone().map_or_else(
                || naiad_core::text::Inline::new(false),
                naiad_core::text::Inline::with_icons,
            ))),
        }
    }

    /// [`Options::theme_config`] for a text output render, which draws no icons.
    fn text_theme_config(&self) -> ThemeConfig {
        ThemeConfig {
            text_output: true,
            inline: Some(std::rc::Rc::new(naiad_core::text::Inline::new(true))),
            ..self.theme_config()
        }
    }

    /// The render's resource limits, as upstream's `resolveLimits` reads them: the defaults
    /// ([`DEFAULT_LIMITS`]), then the root `maxTextSize` and `maxEdges`, then `limits`.
    pub fn resolved_limits(&self) -> Limits {
        Limits::resolve(self.max_text_size, self.max_edges, &self.limits)
    }

    /// Keys [`Options::from_json`] did not know, as dotted paths (`pie.legendPositon`).
    pub fn unknown_keys(&self) -> &[String] {
        &self.unknown_keys
    }

    /// Sets the keys to report as `OPTION_UNKNOWN`, for a binding whose deserializer only
    /// visits known keys (serde-wasm-bindgen reads a struct's fields by name) and that finds
    /// the unknown ones another way.
    pub fn set_unknown_keys(&mut self, keys: Vec<String>) {
        self.unknown_keys = keys;
    }

    /// The warnings about these options themselves, as [`render_with_warnings`] reports them:
    /// `OPTION_UNKNOWN` for each key naiad does not know, and `CONFIG_REMOVED_KEY` (as upstream
    /// reports it) for a key Mermaid v13 removed, such as `themeCSS`. Each has an empty range
    /// at 0.
    #[must_use]
    pub fn warnings(&self) -> Vec<Diagnostic> {
        option_warnings(self)
    }
}

/// Mermaid's `output` integrator option.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OutputOptions {
    /// `cssVariables` (default `true`): only `false` turns the CSS variables off, as upstream
    /// reads it; any other value keeps them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub css_variables: Option<serde_json::Value>,
}

/// A `null` config section is the defaults, as upstream's config merge reads it.
#[allow(dead_code)]
fn null_is_default<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// A path to an ignored key as JSON shows it: `pie.legendPositon`, `flowchart.x[2]`. Steps
/// through an `Option` or a newtype do not show.
fn dotted(path: &serde_ignored::Path<'_>) -> String {
    use serde_ignored::Path;
    match path {
        Path::Root => String::new(),
        Path::Seq { parent, index } => format!("{}[{index}]", dotted(parent)),
        Path::Map { parent, key } => match dotted(parent) {
            p if p.is_empty() => key.clone(),
            p => format!("{p}.{key}"),
        },
        Path::Some { parent }
        | Path::NewtypeStruct { parent }
        | Path::NewtypeVariant { parent } => dotted(parent),
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            id: "naiad".into(),
            font_size: None,
            theme: None,
            theme_variables: None,
            font_family: None,
            layout: None,
            wrap: None,
            curve: None,
            markdown_always_on: None,
            line_hops: None,
            security_level: None,
            link_schemes: None,
            output: OutputOptions::default(),
            icon_packs: None,
            max_text_size: None,
            max_edges: None,
            limits: LimitOptions::default(),
            ascii: AsciiConfig::default(),
            #[cfg(feature = "raster")]
            raster: RasterConfig::default(),
            #[cfg(feature = "pie")]
            pie: naiad_pie::PieConfig::default(),
            #[cfg(feature = "flowchart")]
            flowchart: naiad_flowchart::FlowchartConfig::default(),
            #[cfg(feature = "sequence")]
            sequence: naiad_sequence::SequenceConfig::default(),
            #[cfg(feature = "class")]
            class: naiad_class::ClassConfig::default(),
            #[cfg(feature = "state")]
            state: naiad_state::StateConfig::default(),
            #[cfg(feature = "er")]
            er: naiad_er::ErConfig::default(),
            #[cfg(feature = "journey")]
            journey: naiad_journey::JourneyConfig::default(),
            #[cfg(feature = "timeline")]
            timeline: naiad_timeline::TimelineConfig::default(),
            #[cfg(feature = "quadrant")]
            quadrant_chart: naiad_quadrant::QuadrantChartConfig::default(),
            #[cfg(feature = "gantt")]
            gantt: naiad_gantt::GanttConfig::default(),
            #[cfg(feature = "gitgraph")]
            git_graph: naiad_gitgraph::GitGraphConfig::default(),
            #[cfg(feature = "xychart")]
            xy_chart: naiad_xychart::XyChartConfig::default(),
            #[cfg(feature = "packet")]
            packet: naiad_packet::PacketConfig::default(),
            #[cfg(feature = "radar")]
            radar: naiad_radar::RadarConfig::default(),
            #[cfg(feature = "treemap")]
            treemap: naiad_treemap::TreemapConfig::default(),
            #[cfg(feature = "eventmodeling")]
            eventmodeling: naiad_eventmodeling::EventModelingConfig::default(),
            #[cfg(feature = "treeview")]
            tree_view: naiad_treeview::TreeViewConfig::default(),
            #[cfg(feature = "sankey")]
            sankey: naiad_sankey::SankeyConfig::default(),
            #[cfg(feature = "mindmap")]
            mindmap: naiad_mindmap::MindmapConfig::default(),
            #[cfg(feature = "c4")]
            c4: naiad_c4::C4Config::default(),
            #[cfg(feature = "c4")]
            c4beta: naiad_c4::C4BetaConfig::default(),
            #[cfg(feature = "architecture")]
            architecture: naiad_architecture::ArchitectureConfig::default(),
            #[cfg(feature = "requirement")]
            requirement: naiad_requirement::RequirementConfig::default(),
            #[cfg(feature = "block")]
            block: naiad_block::BlockConfig::default(),
            #[cfg(feature = "kanban")]
            kanban: naiad_kanban::KanbanConfig::default(),
            #[cfg(feature = "cynefin")]
            cynefin: naiad_cynefin::CynefinConfig::default(),
            #[cfg(feature = "ishikawa")]
            ishikawa: naiad_ishikawa::IshikawaConfig::default(),
            #[cfg(feature = "venn")]
            venn: naiad_venn::VennConfig::default(),
            #[cfg(feature = "json")]
            json: naiad_json::JsonConfig::default(),
            #[cfg(feature = "zenuml")]
            zenuml: naiad_zenuml::ZenumlConfig::default(),
            #[cfg(feature = "wardley")]
            wardley: naiad_wardley::WardleyConfig::default(),
            #[cfg(feature = "railroad")]
            railroad: naiad_railroad::RailroadConfig::default(),
            #[cfg(feature = "usecase")]
            usecase: naiad_usecase::UsecaseConfig::default(),
            swimlane: naiad_core::layout::swimlane::SwimlaneSection::default(),
            grid: naiad_core::layout::grid::GridSection::default(),
            #[cfg(feature = "agentflow")]
            agentflow: naiad_agentflow::AgentflowSection::default(),
            unknown_keys: Vec::new(),
            section_markdown: Vec::new(),
        }
    }
}

/// The unit of a [`Range`] offset, for bindings whose strings do not index by UTF-8 byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OffsetUnit {
    /// UTF-8 bytes, as naiad reports them (Rust, C, Elixir binaries).
    Utf8,
    /// UTF-16 code units (JavaScript strings).
    Utf16,
    /// Unicode scalar values (Python strings).
    Char,
}

/// Rewrites the ranges of `diagnostics`, UTF-8 byte offsets into `src`, as offsets in `unit`,
/// so that slicing the source string in a binding's language gives the right text. Offsets
/// inside a character or past the end are rounded down to a character boundary.
pub fn convert_ranges(src: &str, diagnostics: &mut [Diagnostic], unit: OffsetUnit) {
    if unit == OffsetUnit::Utf8 || src.is_ascii() {
        return;
    }
    // One forward pass over the source for all offsets, in order.
    let mut offsets: Vec<usize> = diagnostics
        .iter()
        .flat_map(|d| [d.range.start, d.range.end])
        .collect();
    offsets.sort_unstable();
    offsets.dedup();
    let mut converted = Vec::with_capacity(offsets.len());
    let (mut byte, mut count) = (0, 0);
    let mut chars = src.chars();
    for &target in &offsets {
        let target = target.min(src.len());
        while let Some(c) = chars.clone().next() {
            if byte + c.len_utf8() > target {
                break;
            }
            chars.next();
            byte += c.len_utf8();
            count += match unit {
                OffsetUnit::Utf16 => c.len_utf16(),
                _ => 1,
            };
        }
        converted.push(count);
    }
    let lookup = |at: usize| converted[offsets.binary_search(&at).expect("collected above")];
    for d in diagnostics {
        d.range = Range::new(lookup(d.range.start), lookup(d.range.end));
    }
}

/// A render result that carries warnings: [`Rendered`] (SVG) or [`TextRendered`] (text).
pub trait WithWarnings {
    /// The warnings.
    fn warnings_mut(&mut self) -> &mut Vec<Diagnostic>;
}

impl WithWarnings for Rendered {
    fn warnings_mut(&mut self) -> &mut Vec<Diagnostic> {
        &mut self.warnings
    }
}

#[cfg(feature = "raster")]
impl WithWarnings for ImageRendered {
    fn warnings_mut(&mut self) -> &mut Vec<Diagnostic> {
        &mut self.warnings
    }
}

impl WithWarnings for TextRendered {
    fn warnings_mut(&mut self) -> &mut Vec<Diagnostic> {
        &mut self.warnings
    }
}

/// [`convert_ranges`] for every diagnostic a render result carries: the warnings, or the
/// diagnostics of a parse error. Takes the result of [`render_with_warnings`] or
/// [`render_ascii_with_warnings`].
pub fn convert_result_ranges<R: WithWarnings>(
    src: &str,
    result: &mut Result<R, Error>,
    unit: OffsetUnit,
) {
    match result {
        Ok(rendered) => convert_ranges(src, rendered.warnings_mut(), unit),
        Err(Error::Parse { diagnostics }) => convert_ranges(src, diagnostics, unit),
        Err(_) => {}
    }
}

/// The id of the diagram type `src` is written in (`pie`, `flowchart`, `gantt`, …), if any.
///
/// Every type upstream Mermaid detects is detected, including those Mermaid v13 cannot
/// render (see [`DIAGRAMS`]); [`render`] fails with [`Error::UnsupportedDiagram`] for the
/// ones this build does not render.
pub fn detect(src: &str) -> Option<&'static str> {
    detect::detect_in(src, &preprocess(src)).map(|d| d.id)
}

/// How a diagram this build renders is rendered: the source, its preprocessing, the options
/// with the source's own config merged in, and the theme options.
type RenderFn = fn(&str, &Preprocessed, &Options, &ThemeConfig) -> Result<Rendered, Error>;

/// The renderer for a diagram id, when this build has it. Adding a diagram adds one arm here
/// (and a config section to [`Options`]).
/// The `c4` section with the root `wrap`, which wraps relation and boundary texts with
/// `c4.wrap`.
#[cfg(feature = "c4")]
fn c4_config(o: &Options) -> naiad_c4::C4Config {
    let mut config = o.c4.clone();
    config.root_wrap = match o.wrap {
        Some(serde_json::Value::Bool(b)) => Some(b),
        _ => None,
    };
    config.beta = o.c4beta.clone();
    // c4-beta names the engine it ignores as upstream's `String(layout)` does.
    config.root_layout = match &o.layout {
        Some(serde_json::Value::String(s)) => Some(s.clone()),
        Some(serde_json::Value::Number(n)) => n.as_f64().map(naiad_core::jsnum::to_string),
        Some(serde_json::Value::Bool(b)) => Some(b.to_string()),
        _ => None,
    };
    config
}

fn renderer(id: &str) -> Option<RenderFn> {
    match id {
        #[cfg(feature = "pie")]
        naiad_pie::ID => Some(|src, pre, o, theme| {
            naiad_pie::render_preprocessed(
                src,
                pre,
                &o.pie,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        // `swimlane-beta` is a flowchart on the `swimlane` layout (D534).
        #[cfg(feature = "flowchart")]
        naiad_flowchart::ID | "swimlane" => Some(|src, pre, o, theme| {
            naiad_flowchart::render_preprocessed(
                src,
                pre,
                &flowchart_config(o),
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "sequence")]
        naiad_sequence::ID => Some(|src, pre, o, theme| {
            // The root `wrap` wraps labels too, as upstream reads it.
            let mut config = o.sequence.clone().with_root_font_size(o.font_size.clone());
            config.wrap |= o.wrap == Some(serde_json::Value::Bool(true));
            naiad_sequence::render_preprocessed(
                src,
                pre,
                &config,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "class")]
        naiad_class::ID => Some(|src, pre, o, theme| {
            naiad_class::render_preprocessed(
                src,
                pre,
                &o.class,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "state")]
        naiad_state::ID => Some(|src, pre, o, theme| {
            naiad_state::render_preprocessed(
                src,
                pre,
                &o.state,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "er")]
        naiad_er::ID => Some(|src, pre, o, theme| {
            naiad_er::render_preprocessed(
                src,
                pre,
                &o.er,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "journey")]
        naiad_journey::ID => Some(|src, pre, o, theme| {
            naiad_journey::render_preprocessed(
                src,
                pre,
                &o.journey,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "timeline")]
        naiad_timeline::ID => Some(|src, pre, o, theme| {
            // Box heights scale with the root `fontSize`, as upstream draws them.
            let mut config = o.timeline.clone();
            config.font_size = naiad_timeline::Length::from_value(o.font_size.clone());
            naiad_timeline::render_preprocessed(
                src,
                pre,
                &config,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "quadrant")]
        naiad_quadrant::ID => Some(|src, pre, o, theme| {
            naiad_quadrant::render_preprocessed(
                src,
                pre,
                &o.quadrant_chart,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "info")]
        naiad_info::ID => Some(|src, pre, o, theme| {
            naiad_info::render_preprocessed(
                src,
                pre,
                &naiad_info::InfoConfig::default(),
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "packet")]
        naiad_packet::ID => Some(|src, pre, o, theme| {
            naiad_packet::render_preprocessed(
                src,
                pre,
                &o.packet,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "sankey")]
        naiad_sankey::ID => Some(|src, pre, o, theme| {
            naiad_sankey::render_preprocessed(
                src,
                pre,
                &o.sankey,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "cynefin")]
        naiad_cynefin::ID => Some(|src, pre, o, theme| {
            naiad_cynefin::render_preprocessed(
                src,
                pre,
                &o.cynefin,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "radar")]
        naiad_radar::ID => Some(|src, pre, o, theme| {
            naiad_radar::render_preprocessed(
                src,
                pre,
                &o.radar,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "mindmap")]
        naiad_mindmap::ID => Some(|src, pre, o, theme| {
            let layout = o.layout.as_ref().and_then(serde_json::Value::as_str);
            naiad_mindmap::render_with_engine(
                src,
                pre,
                &o.mindmap,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
                match naiad_mindmap::engine_for(layout) {
                    naiad_mindmap::Engine::Graph(engine) => {
                        naiad_mindmap::Engine::Graph(tuned(engine, o))
                    }
                    engine => engine,
                },
            )
        }),
        #[cfg(feature = "gantt")]
        naiad_gantt::ID => Some(|src, pre, o, theme| {
            naiad_gantt::render_preprocessed(
                src,
                pre,
                &o.gantt,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "gitgraph")]
        naiad_gitgraph::ID => Some(|src, pre, o, theme| {
            naiad_gitgraph::render_preprocessed(
                src,
                pre,
                &o.git_graph,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "xychart")]
        naiad_xychart::ID => Some(|src, pre, o, theme| {
            naiad_xychart::render_preprocessed(
                src,
                pre,
                &o.xy_chart,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "treemap")]
        naiad_treemap::ID => Some(|src, pre, o, theme| {
            naiad_treemap::render_preprocessed(
                src,
                pre,
                &o.treemap,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "eventmodeling")]
        naiad_eventmodeling::ID => Some(|src, pre, o, theme| {
            naiad_eventmodeling::render_preprocessed(
                src,
                pre,
                &o.eventmodeling,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "treeview")]
        naiad_treeview::ID => Some(|src, pre, o, theme| {
            naiad_treeview::render_preprocessed(
                src,
                pre,
                &o.tree_view,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "c4")]
        naiad_c4::ID | naiad_c4::BETA_ID => Some(|src, pre, o, theme| {
            naiad_c4::render_preprocessed(
                src,
                pre,
                &c4_config(o),
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "architecture")]
        naiad_architecture::ID => Some(|src, pre, o, theme| {
            let layout = o.layout.as_ref().and_then(serde_json::Value::as_str);
            naiad_architecture::render_with_layout(
                src,
                pre,
                &o.architecture,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
                tuned(naiad_architecture::engine_for(layout), o),
                layout,
            )
        }),
        #[cfg(feature = "block")]
        naiad_block::ID => Some(|src, pre, o, theme| {
            naiad_block::render_preprocessed(
                src,
                pre,
                &o.block,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "requirement")]
        naiad_requirement::ID => Some(|src, pre, o, theme| {
            naiad_requirement::render_preprocessed(
                src,
                pre,
                &o.requirement,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "kanban")]
        naiad_kanban::ID => Some(|src, pre, o, theme| {
            naiad_kanban::render_preprocessed(
                src,
                pre,
                &o.kanban,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "ishikawa")]
        naiad_ishikawa::ID => Some(|src, pre, o, theme| {
            naiad_ishikawa::render_preprocessed(
                src,
                pre,
                &o.ishikawa,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "venn")]
        naiad_venn::ID => Some(|src, pre, o, theme| {
            naiad_venn::render_preprocessed(
                src,
                pre,
                &o.venn,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "json")]
        naiad_json::ID => Some(|src, pre, o, theme| {
            naiad_json::render_preprocessed(
                src,
                pre,
                &o.json,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "zenuml")]
        naiad_zenuml::ID => Some(|src, pre, o, theme| {
            naiad_zenuml::render_preprocessed(
                src,
                pre,
                &o.zenuml,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "wardley")]
        naiad_wardley::ID => Some(|src, pre, o, theme| {
            naiad_wardley::render_preprocessed(
                src,
                pre,
                &o.wardley,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "railroad")]
        naiad_railroad::ID
        | naiad_railroad::EBNF_ID
        | naiad_railroad::ABNF_ID
        | naiad_railroad::PEG_ID => Some(|src, pre, o, theme| {
            naiad_railroad::render_preprocessed(
                src,
                pre,
                &o.railroad,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "usecase")]
        naiad_usecase::ID => Some(|src, pre, o, theme| {
            naiad_usecase::render_preprocessed(
                src,
                pre,
                &o.usecase,
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "agentflow")]
        naiad_agentflow::ID => Some(|src, pre, o, theme| {
            naiad_agentflow::render_preprocessed(
                src,
                pre,
                &agentflow_config(o),
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        _ => None,
    }
}

/// The agentflow diagram's settings: upstream reads the `agentflow` section and parts of the
/// `flowchart` section. Upstream's config has no `flowchart.curve` unless the source or options
/// set one; `Options` holds the default (`rounded`) in its place, so that one counts as unset
/// (as for requirement diagrams).
#[cfg(feature = "agentflow")]
fn agentflow_config(o: &Options) -> naiad_agentflow::AgentflowConfig {
    #[cfg(feature = "flowchart")]
    let flowchart = {
        let mut f = serde_json::to_value(&o.flowchart).unwrap_or_default();
        if let Some(map) = f.as_object_mut()
            && map.get("curve").and_then(serde_json::Value::as_str) == Some("rounded")
        {
            map.remove("curve");
        }
        f
    };
    #[cfg(not(feature = "flowchart"))]
    let flowchart = serde_json::Value::Null;
    let agentflow = serde_json::to_value(&o.agentflow).unwrap_or_default();
    let mut config = naiad_agentflow::AgentflowConfig::from_json(&flowchart, &agentflow);
    config.max_text_size = o.max_text_size.map(Limit::get);
    config
}

/// How a diagram this build draws as text is drawn.
type AsciiFn = fn(
    &str,
    &Preprocessed,
    &Options,
    &naiad_core::ascii::AsciiOptions,
    &str,
    &naiad_core::theme::ThemeConfig,
) -> Result<TextRendered, Error>;

/// The text renderer for a diagram id, when the type has one and this build has it.
fn ascii_renderer(id: &str) -> Option<AsciiFn> {
    match id {
        #[cfg(feature = "flowchart")]
        naiad_flowchart::ID | "swimlane" => Some(|src, pre, o, ascii, layout, theme| {
            naiad_flowchart::render_ascii_preprocessed(
                src,
                pre,
                &flowchart_config(o),
                theme,
                ascii,
                layout,
                &o.id,
            )
        }),
        #[cfg(feature = "sequence")]
        naiad_sequence::ID => Some(|src, pre, o, ascii, _layout, theme| {
            let mut config = o.sequence.clone().with_root_font_size(o.font_size.clone());
            config.wrap |= o.wrap == Some(serde_json::Value::Bool(true));
            naiad_sequence::render_ascii_preprocessed(src, pre, &config, theme, ascii, &o.id)
        }),
        #[cfg(feature = "er")]
        naiad_er::ID => Some(|src, pre, o, ascii, layout, theme| {
            naiad_er::render_ascii_preprocessed(src, pre, &o.er, theme, ascii, layout, &o.id)
        }),
        #[cfg(feature = "requirement")]
        naiad_requirement::ID => Some(|src, pre, o, ascii, layout, theme| {
            naiad_requirement::render_ascii_preprocessed(
                src,
                pre,
                &o.requirement,
                theme,
                ascii,
                layout,
                &o.id,
            )
        }),
        #[cfg(feature = "info")]
        naiad_info::ID => Some(|src, pre, o, _ascii, _layout, theme| {
            naiad_info::render_ascii_preprocessed(
                src,
                pre,
                &naiad_info::InfoConfig::default(),
                theme,
                &naiad_core::text::TableMeasurer,
                &o.id,
            )
        }),
        #[cfg(feature = "packet")]
        naiad_packet::ID => Some(|src, pre, o, ascii, _layout, theme| {
            naiad_packet::render_ascii_preprocessed(src, pre, &o.packet, theme, ascii, &o.id)
        }),
        #[cfg(feature = "kanban")]
        naiad_kanban::ID => Some(|src, pre, o, ascii, _layout, theme| {
            naiad_kanban::render_ascii_preprocessed(src, pre, &o.kanban, theme, ascii, &o.id)
        }),
        #[cfg(feature = "ishikawa")]
        naiad_ishikawa::ID => Some(|src, pre, o, ascii, _layout, theme| {
            naiad_ishikawa::render_ascii_preprocessed(src, pre, theme, ascii, &o.id)
        }),
        #[cfg(feature = "treeview")]
        naiad_treeview::ID => Some(|src, pre, o, ascii, _layout, theme| {
            naiad_treeview::render_ascii_preprocessed(src, pre, &o.tree_view, theme, ascii, &o.id)
        }),
        #[cfg(feature = "railroad")]
        naiad_railroad::ID
        | naiad_railroad::EBNF_ID
        | naiad_railroad::ABNF_ID
        | naiad_railroad::PEG_ID => Some(|src, pre, o, ascii, _layout, theme| {
            naiad_railroad::render_ascii_preprocessed(src, pre, &o.railroad, theme, ascii, &o.id)
        }),
        #[cfg(feature = "usecase")]
        naiad_usecase::ID => Some(|src, pre, o, ascii, layout, theme| {
            naiad_usecase::render_ascii_preprocessed(
                src, pre, &o.usecase, theme, ascii, layout, &o.id,
            )
        }),
        #[cfg(feature = "json")]
        naiad_json::ID => Some(|src, pre, o, ascii, layout, theme| {
            naiad_json::render_ascii_preprocessed(src, pre, &o.json, theme, ascii, layout, &o.id)
        }),
        #[cfg(feature = "c4")]
        naiad_c4::ID | naiad_c4::BETA_ID => Some(|src, pre, o, ascii, _layout, theme| {
            naiad_c4::render_ascii_preprocessed(src, pre, &c4_config(o), theme, ascii, &o.id)
        }),
        #[cfg(feature = "block")]
        naiad_block::ID => Some(|src, pre, o, ascii, _layout, theme| {
            naiad_block::render_ascii_preprocessed(src, pre, &o.block, theme, ascii, &o.id)
        }),
        #[cfg(feature = "agentflow")]
        naiad_agentflow::ID => Some(|src, pre, o, ascii, layout, theme| {
            naiad_agentflow::render_ascii_preprocessed(
                src,
                pre,
                &agentflow_config(o),
                theme,
                ascii,
                layout,
                &o.id,
            )
        }),
        _ => None,
    }
}

/// Renders a diagram to an SVG document with the deterministic table measurer.
///
/// # Errors
///
/// [`Error::Parse`] with diagnostics when the source or its front matter has errors,
/// [`Error::UnknownDiagram`] when no diagram type matches, [`Error::UnsupportedDiagram`] when
/// the type is not in this build, and [`Error::Internal`] when the diagram cannot be drawn
/// for another reason (as upstream's `INTERNAL`).
pub fn render(src: &str, options: &Options) -> Result<String, Error> {
    render_with_warnings(src, options).map(|r| r.svg)
}

/// [`render`], with the warnings found on the way: dropped styles, refused links, icons that
/// were not drawn, config in the source that does not apply (`CONFIG_UNKNOWN_KEY`,
/// `CONFIG_SECURE_KEY`, …), unknown option keys (`OPTION_UNKNOWN`), and the like.
///
/// Config in the source, the front matter's `config` and `%%{init}%%` directives, is merged
/// over `options` as Mermaid merges it over `initialize()`.
///
/// # Errors
///
/// As [`render`].
pub fn render_with_warnings(src: &str, options: &Options) -> Result<Rendered, Error> {
    let mut result = render_unclamped(src, options);
    clamp_result(src, &mut result);
    result
}

/// End-of-text ranges in a result's warnings or parse error moved onto the last line with text
/// (D947), as upstream's errors and analyser report them.
fn clamp_result<R: WithWarnings>(src: &str, result: &mut Result<R, Error>) {
    match result {
        Ok(r) => naiad_core::error::clamp_eof(src, r.warnings_mut()),
        Err(Error::Parse { diagnostics }) => naiad_core::error::clamp_eof(src, diagnostics),
        Err(_) => {}
    }
}

fn render_unclamped(src: &str, options: &Options) -> Result<Rendered, Error> {
    let (pre, render, resolved) = prepare(src, options, |diagram| {
        renderer(diagram.id).ok_or_else(|| Error::UnsupportedDiagram {
            diagram: diagram.id.into(),
        })
    })?;
    let options = resolved.options.as_deref().unwrap_or(options);
    let mut theme = options.theme_config();
    resolved.apply_appearance(&mut theme);
    apply_engine(&mut theme, options, &resolved);
    theme.warnings = resolved.layout_warnings;
    let mut rendered = render(src, &pre, options, &theme)?;
    post_render(&theme, &mut rendered)?;
    limit_error(theme.limits.check_output(&rendered.svg))?;
    let mut warnings = option_warnings(options);
    warnings.append(&mut rendered.warnings);
    hint_packages(
        &mut warnings,
        theme.inline.as_ref().is_some_and(|i| i.icons().is_some()),
    );
    rendered.warnings = warnings;
    Ok(rendered)
}

/// Upstream's `hint` (mermaid `errors.ts`, D700): a warning about a package core never names
/// ends with it while no registered plugin declares the key that package owns. naiad has no
/// HTML labels plugin, so a removed `htmlLabels` key names
/// `@mermaid-js/plugin-html-labels`. (`LOOK_REMOVED` names its package where core writes it.)
/// A `*_NOT_RENDERED` warning names `@mermaid-js/mermaid-max` (beta.6), except an icon one while
/// the icons extension is on (`icons`).
fn hint_packages(warnings: &mut [Diagnostic], icons: bool) {
    const HINT: &str = " For HTML labels, register @mermaid-js/plugin-html-labels.";
    const MAX: &str = " Use @mermaid-js/mermaid-max or see the v13 migration guide.";
    for w in warnings {
        if w.code == "CONFIG_REMOVED_KEY"
            && !w.message.ends_with(HINT)
            && w.message
                .strip_prefix("Config key \"")
                .and_then(|m| m.split_once('"'))
                .is_some_and(|(path, _)| path.ends_with("htmlLabels"))
        {
            w.message.push_str(HINT);
        }
        // Missing HTML labels, math or icons name mermaid-max, unless the render draws them:
        // naiad draws icons with the icons extension on, and never math.
        if w.code.ends_with("_NOT_RENDERED")
            && !(icons && w.code.starts_with('I'))
            && !w.message.ends_with(MAX)
        {
            w.message.push_str(MAX);
        }
    }
}

/// The icons extension's `postRender`, when the render has icon packs: label icons take
/// their label's colour, and the render's icon warnings follow the diagram's. As upstream, what
/// it leaves is checked against the SVG allow-list again: numbers it refuses fail the render.
fn post_render(
    theme: &naiad_core::theme::ThemeConfig,
    rendered: &mut Rendered,
) -> Result<(), Error> {
    if let Some(inline) = &theme.inline {
        if let Some(problem) = naiad_core::icons::post_render(inline, &mut rendered.svg) {
            return Err(Error::Internal {
                message: format!(
                    "An extension's postRender output fails the allow-list: {problem}"
                ),
            });
        }
        rendered.warnings.append(&mut inline.take());
    }
    Ok(())
}

/// A breached limit as the render's error: upstream's `LIMIT` error, which carries the one
/// limit diagnostic.
fn limit_error(check: Result<(), Diagnostic>) -> Result<(), Error> {
    check.map_err(|d| Error::Parse {
        diagnostics: vec![d],
    })
}

/// The `flowchart` section with the `swimlane` section's `curve`, which a `swimlane-beta`
/// diagram reads first (D761).
#[cfg(feature = "flowchart")]
fn flowchart_config(o: &Options) -> std::borrow::Cow<'_, naiad_flowchart::FlowchartConfig> {
    match o.swimlane.curve.as_ref().and_then(|c| c.as_str()) {
        Some(curve) => {
            let mut config = o.flowchart.clone();
            config.swimlane_curve = Some(curve.to_owned());
            std::borrow::Cow::Owned(config)
        }
        None => std::borrow::Cow::Borrowed(&o.flowchart),
    }
}

/// `engine` with what its config section in `options` sets.
fn tuned(
    engine: naiad_core::layout::GraphEngine,
    options: &Options,
) -> naiad_core::layout::GraphEngine {
    use naiad_core::layout::GraphEngine;
    match engine {
        GraphEngine::Swimlane(_) => GraphEngine::Swimlane(options.swimlane.tuning()),
        GraphEngine::Grid(_) => options.grid.engine(),
        engine => engine,
    }
}

/// Sets the graph layout engine `resolved` names on `theme`. An engine with a config section
/// (`swimlane`, `grid`) also has its `lineHops` (default `arc`) set the line-hop style of a
/// graph diagram, as upstream's `hopStyle` reads the engine's section.
fn apply_engine(
    theme: &mut naiad_core::theme::ThemeConfig,
    options: &Options,
    resolved: &source_config::Resolved,
) {
    if !resolved.graph {
        return;
    }
    theme.engine = tuned(
        naiad_core::layout::GraphEngine::named(Some(&resolved.layout)),
        options,
    );
    let section = match resolved.layout.as_str() {
        "swimlane" => Some(&options.swimlane.line_hops),
        "grid" => Some(&options.grid.line_hops),
        _ => None,
    };
    if let Some(own) = section {
        theme.line_hops = naiad_core::svg::HopStyle::with_section(
            options.line_hops.as_ref(),
            own.as_ref(),
            &serde_json::Value::String("arc".into()),
        );
    }
}

/// The steps both outputs share: preprocess (failing on its errors), detect the type, pick
/// its renderer with `pick`, and merge the source's config over `options`, its warnings
/// after the preprocessor's, as upstream reports them.
fn prepare<R>(
    src: &str,
    options: &Options,
    pick: impl FnOnce(&Diagram) -> Result<R, Error>,
) -> Result<(Preprocessed, R, source_config::Resolved), Error> {
    // Upstream's first step: the source limit, before the text is read at all.
    limit_error(options.resolved_limits().check_source(src))?;
    let mut pre = preprocess(src);
    if pre
        .diagnostics
        .iter()
        .any(|d| d.severity == Severity::Error)
    {
        return Err(Error::Parse {
            diagnostics: pre.diagnostics,
        });
    }
    // Upstream's registry throws a `SYNTAX` error, with no diagnostic of its own, for a body
    // that starts with `---` (a front matter that never opened or closed), before it tries any
    // type. naiad gives it as one `SYNTAX` error diagnostic.
    let start = diagram_start(src, &pre);
    if src[start..].trim_start_matches(is_space).starts_with("---") {
        return Err(Error::Parse {
            diagnostics: vec![Diagnostic::error(
                "SYNTAX",
                "Diagrams beginning with --- are not valid. If you were trying to use a YAML front-matter, please ensure that you've correctly opened and closed the YAML front-matter with un-indented `---` blocks",
                Range::new(start, start + 3),
            )],
        });
    }
    let diagram = detect::detect_in(src, &pre).ok_or(Error::UnknownDiagram)?;
    let render = pick(diagram)?;
    let elk =
        diagram.id == "flowchart" && src[diagram_start(src, &pre)..].starts_with("flowchart-elk");
    let mut resolved = source_config::resolve(&pre, diagram.id, elk, options);
    pre.diagnostics.append(&mut resolved.warnings);
    Ok((pre, render, resolved))
}

/// Draws a diagram as text in character cells (upstream's `format: 'ascii'`): Unicode box
/// drawing, or plain ASCII with `{"ascii": {"charset": "ascii"}}`. The text has `\n` line
/// ends and no trailing spaces. Flowcharts, sequence diagrams, ER, info, packet, kanban, ishikawa,
/// treeView, requirement, railroad, block, C4, use case, agentflow and JSON diagrams have a
/// text form, as in Mermaid.
///
/// ```
/// # #[cfg(feature = "flowchart")] {
/// let text = naiad::render_ascii("flowchart LR\n  A --> B", &naiad::Options::default()).unwrap();
/// assert_eq!(text, "┌───┐      ┌───┐\n│ A ├─────►│ B │\n└───┘      └───┘");
/// # }
/// ```
///
/// # Errors
///
/// As [`render`], and [`Error::UnsupportedFormat`] for a diagram type without a text form.
pub fn render_ascii(src: &str, options: &Options) -> Result<String, Error> {
    render_ascii_with_warnings(src, options).map(|r| r.text)
}

/// [`render_ascii`], with the drawing's size in cells and the warnings found on the way:
/// features text output has no form for (`ASCII_DROPPED`), shapes drawn as plain boxes
/// (`ASCII_SHAPE`), edges without a free lane (`ASCII_ROUTE`), a drawing wider than
/// `ascii.maxWidth` (`ASCII_TOO_WIDE`), and the warnings [`render_with_warnings`] gives.
///
/// # Errors
///
/// As [`render_ascii`].
pub fn render_ascii_with_warnings(src: &str, options: &Options) -> Result<TextRendered, Error> {
    render_ascii_with_overrides(src, options, &AsciiConfig::default())
}

/// [`render_ascii_with_warnings`] with explicit text options, as upstream's per-call `ascii`
/// options and its CLI's `--charset` and `--width`: each key set in `overrides` wins over the
/// same key of `options.ascii` and of the diagram's own config.
///
/// # Errors
///
/// As [`render_ascii`].
pub fn render_ascii_with_overrides(
    src: &str,
    options: &Options,
    overrides: &AsciiConfig,
) -> Result<TextRendered, Error> {
    let mut result = render_ascii_unclamped(src, options, overrides);
    clamp_result(src, &mut result);
    result
}

fn render_ascii_unclamped(
    src: &str,
    options: &Options,
    overrides: &AsciiConfig,
) -> Result<TextRendered, Error> {
    let (pre, render, resolved) = prepare(src, options, |diagram| {
        ascii_renderer(diagram.id).ok_or_else(|| {
            // A type Mermaid v13 draws, but not as text; a type this build does not draw at all
            // fails as it does for SVG.
            if diagram.in_mermaid_v13 && diagram.supported() {
                Error::UnsupportedFormat {
                    diagram: diagram.id.into(),
                    format: "ascii".into(),
                }
            } else {
                Error::UnsupportedDiagram {
                    diagram: diagram.id.into(),
                }
            }
        })
    })?;
    let options = resolved.options.as_deref().unwrap_or(options);
    // Text output always lays out with the built-in engine: no layout warnings but its own.
    let ascii = naiad_core::ascii::ascii_options(&options.ascii, overrides);
    let mut theme = options.text_theme_config();
    resolved.apply_appearance(&mut theme);
    let mut rendered = render(src, &pre, options, &ascii, &resolved.layout, &theme)?;
    limit_error(options.resolved_limits().check_output(&rendered.text))?;
    let mut warnings = option_warnings(options);
    warnings.append(&mut rendered.warnings);
    let max_width = ascii.max_width;
    // Never cropped; say so when it still does not fit.
    if let Some(max) = max_width
        && rendered.columns > max as usize
    {
        warnings.push(Diagnostic::warning(
            "ASCII_TOO_WIDE",
            format!(
                "The drawing is {} columns wide; ascii.maxWidth is {max}.",
                rendered.columns
            ),
            Range::default(),
        ));
    }
    hint_packages(&mut warnings, false);
    rendered.warnings = warnings;
    Ok(rendered)
}

/// A diagram drawn as an image: the encoded file, its size in pixels, and the warnings.
#[cfg(feature = "raster")]
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ImageRendered {
    /// The PNG or JPEG file.
    pub data: Vec<u8>,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// What [`render_with_warnings`] warns about, and the image's own warnings.
    pub warnings: Vec<Diagnostic>,
}

/// Draws a diagram as a PNG or JPEG image (naiad's own output; Mermaid draws SVG only).
///
/// The SVG is drawn with [resvg](https://github.com/linebender/resvg) at `raster.scale`
/// pixels per SVG unit (default 1) or `raster.width` pixels wide, on a `raster.background`
/// (default white). Text is drawn with the embedded Liberation Sans, which has Arial's
/// metrics, the font naiad measures text with by default; other font families fall back to
/// it unless [`render_image_with_fonts`] adds them. Under `theme: "auto"` the image takes the
/// light colours. Nothing is fetched: `<image>` elements are left out.
///
/// ```
/// # #[cfg(feature = "pie")] {
/// let png = naiad::render_image(
///     "pie\n  \"Dogs\" : 386\n  \"Cats\" : 85",
///     &naiad::Options::default(),
///     naiad::ImageFormat::Png,
/// )
/// .unwrap();
/// assert!(png.starts_with(b"\x89PNG"));
/// # }
/// ```
///
/// # Errors
///
/// As [`render`], and [`Error::Internal`] when the image cannot be drawn or encoded.
#[cfg(feature = "raster")]
pub fn render_image(src: &str, options: &Options, format: ImageFormat) -> Result<Vec<u8>, Error> {
    render_image_with_warnings(src, options, format).map(|r| r.data)
}

/// [`render_image`], with the image's size and the warnings: those of
/// [`render_with_warnings`], a `raster` option that does not read (`RASTER_OPTION`), images
/// left out (`RASTER_IMAGE_SKIPPED`), HTML labels left out (`RASTER_HTML_SKIPPED`), and an
/// image scaled down to fit [`MAX_SIDE`] and [`MAX_PIXELS`] (`RASTER_TOO_LARGE`).
///
/// # Errors
///
/// As [`render_image`].
#[cfg(feature = "raster")]
pub fn render_image_with_warnings(
    src: &str,
    options: &Options,
    format: ImageFormat,
) -> Result<ImageRendered, Error> {
    render_image_with_fonts(src, options, format, &[])
}

/// [`render_image_with_warnings`] with more fonts to draw text with: the bytes of TrueType or
/// OpenType files or collections, tried by family name before the embedded Liberation Sans.
///
/// # Errors
///
/// As [`render_image`].
#[cfg(feature = "raster")]
pub fn render_image_with_fonts(
    src: &str,
    options: &Options,
    format: ImageFormat,
    fonts: &[&[u8]],
) -> Result<ImageRendered, Error> {
    let (rendered, options) = render_literal(src, options)?;
    let mut warnings = rendered.warnings;
    let raster = options.raster.resolve(&mut warnings);
    let image = naiad_raster::rasterize(&rendered.svg, format, &raster, fonts, &mut warnings)?;
    Ok(ImageRendered {
        data: image.data,
        width: image.width,
        height: image.height,
        warnings,
    })
}

/// Renders a diagram to an SVG document that renderers without CSS custom properties can
/// draw, such as usvg and resvg: every theme colour is a literal value instead of a `var()`,
/// and the root `<svg>` has a fixed `width` and `height` (its `viewBox` size). This is the SVG
/// `render_image` draws, for integrators that draw SVG themselves (an editor's preview, a
/// native UI). Unlike [`render`], it is not upstream's output byte for byte, and
/// `theme: "auto"` draws the light colours.
///
/// ```
/// # #[cfg(feature = "pie")] {
/// let svg = naiad::render_flat_svg("pie\n  \"Dogs\" : 386", &naiad::Options::default()).unwrap();
/// assert!(svg.starts_with("<svg") && !svg.contains("var("));
/// # }
/// ```
///
/// # Errors
///
/// As [`render`], and [`Error::Internal`] when the diagram is too large to draw (an infinite
/// size, or one past 32-bit floats, as a diagram whose config overflows writes).
pub fn render_flat_svg(src: &str, options: &Options) -> Result<String, Error> {
    render_flat_svg_with_warnings(src, options).map(|r| r.svg)
}

/// [`render_flat_svg`], with the warnings of [`render_with_warnings`].
///
/// # Errors
///
/// As [`render_flat_svg`].
pub fn render_flat_svg_with_warnings(src: &str, options: &Options) -> Result<Rendered, Error> {
    let (mut rendered, _) = render_literal(src, options)?;
    let flat = naiad_core::svg::flatten(&rendered.svg);
    if let Some(v) = flat.oversized {
        return Err(Error::Internal {
            message: format!("the diagram is too large to draw (viewBox {v})"),
        });
    }
    rendered.svg = flat.svg;
    Ok(rendered)
}

/// [`render_with_warnings`] with the theme's colour aliases declared as literal values
/// ([`ThemeConfig::literal`]), as [`render_flat_svg`] and `render_image` need them, and the
/// options the source's config resolved to.
fn render_literal<'a>(
    src: &str,
    options: &'a Options,
) -> Result<(Rendered, std::borrow::Cow<'a, Options>), Error> {
    let mut result = render_literal_unclamped(src, options);
    match &mut result {
        Ok((r, _)) => naiad_core::error::clamp_eof(src, &mut r.warnings),
        Err(Error::Parse { diagnostics }) => naiad_core::error::clamp_eof(src, diagnostics),
        Err(_) => {}
    }
    result
}

fn render_literal_unclamped<'a>(
    src: &str,
    options: &'a Options,
) -> Result<(Rendered, std::borrow::Cow<'a, Options>), Error> {
    let (pre, render, mut resolved) = prepare(src, options, |diagram| {
        renderer(diagram.id).ok_or_else(|| Error::UnsupportedDiagram {
            diagram: diagram.id.into(),
        })
    })?;
    let options = resolved
        .options
        .take()
        .map_or(std::borrow::Cow::Borrowed(options), |o| {
            std::borrow::Cow::Owned(*o)
        });
    let mut theme = options.theme_config();
    resolved.apply_appearance(&mut theme);
    apply_engine(&mut theme, &options, &resolved);
    theme.warnings = resolved.layout_warnings;
    theme.literal = true;
    let mut rendered = render(src, &pre, &options, &theme)?;
    post_render(&theme, &mut rendered)?;
    // The output limit applies to the SVG before it is flattened or drawn.
    limit_error(theme.limits.check_output(&rendered.svg))?;
    let mut warnings = option_warnings(&options);
    warnings.append(&mut rendered.warnings);
    hint_packages(
        &mut warnings,
        theme.inline.as_ref().is_some_and(|i| i.icons().is_some()),
    );
    rendered.warnings = warnings;
    Ok((rendered, options))
}

/// `OPTION_UNKNOWN` for each key [`Options::from_json`] did not know, or
/// upstream's `CONFIG_REMOVED_KEY` for a key v13 removed. The problem is in the options, not the source,
/// so the range is empty, at 0.
fn option_warnings(options: &Options) -> Vec<Diagnostic> {
    let mut warnings: Vec<Diagnostic> = options
        .unknown_keys
        .iter()
        .map(|key| {
            // A key v13 removed (`themeCSS`, `htmlLabels`, …) gets upstream's
            // `CONFIG_REMOVED_KEY`, as in the source's config, rather than reading as a key
            // naiad lacks.
            match naiad_core::config::removed_key(key) {
                Some((code, message)) => Diagnostic::warning(code, message, Range::default()),
                None => Diagnostic::warning(
                    "OPTION_UNKNOWN",
                    format!("naiad does not know the option `{key}`; it was ignored."),
                    Range::default(),
                ),
            }
        })
        .collect();
    // The same text a render reports, so callers can match the two.
    hint_packages(&mut warnings, false);
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "pie")]
    #[test]
    fn options_are_json() {
        let o: Options =
            serde_json::from_str(r#"{"id":"x","pie":{"legendPosition":"top"}}"#).unwrap();
        assert_eq!(o.id, "x");
        assert_eq!(o.pie.legend_position, naiad_pie::LegendPosition::Top);
        assert!(o.pie.use_max_width);
    }

    #[cfg(all(
        feature = "pie",
        feature = "flowchart",
        feature = "sequence",
        feature = "class",
        feature = "state",
        feature = "er",
        feature = "journey",
        feature = "timeline",
        feature = "quadrant"
    ))]
    #[test]
    fn null_sections_mean_the_defaults() {
        let o: Options = serde_json::from_str(
            r#"{"pie":null,"flowchart":null,"sequence":null,"class":null,"state":null,"er":null,"journey":null,"timeline":null,"quadrantChart":null}"#,
        )
        .unwrap();
        assert_eq!(o, Options::default());
    }

    #[test]
    fn unsupported_and_unknown() {
        let o = Options::default();
        // Every type has a renderer; a build without one of the features lacks it
        // (`swimlane-beta` draws as a flowchart).
        if !cfg!(feature = "flowchart") {
            assert_eq!(
                render("swimlane-beta\n  a", &o),
                Err(Error::UnsupportedDiagram {
                    diagram: "swimlane".into()
                })
            );
        }
        assert_eq!(render("nope", &o), Err(Error::UnknownDiagram));
    }

    #[test]
    fn detects_every_upstream_type() {
        assert_eq!(detect("gantt\n title x"), Some("gantt"));
        assert_eq!(detect("swimlane-beta"), Some("swimlane"));
        assert_eq!(
            DIAGRAMS
                .iter()
                .find(|d| d.id == "swimlane")
                .unwrap()
                .supported(),
            cfg!(feature = "flowchart")
        );
        assert!(DIAGRAMS.iter().any(|d| d.id == "pie" && d.in_mermaid_v13));
        assert_eq!(
            DIAGRAMS.iter().find(|d| d.id == "pie").unwrap().supported(),
            cfg!(feature = "pie")
        );
    }

    #[test]
    fn ranges_convert_to_other_units() {
        let src = "é😀x";
        let at = |start, end| Diagnostic::warning("X", "", Range::new(start, end));
        let mut d = [at(0, 2), at(2, 6), at(6, 7), at(3, 99)];
        convert_ranges(src, &mut d, OffsetUnit::Utf16);
        let r: Vec<_> = d.iter().map(|d| (d.range.start, d.range.end)).collect();
        assert_eq!(r, [(0, 1), (1, 3), (3, 4), (1, 4)]);
        let mut d = [at(2, 6), at(6, 7)];
        convert_ranges(src, &mut d, OffsetUnit::Char);
        let r: Vec<_> = d.iter().map(|d| (d.range.start, d.range.end)).collect();
        assert_eq!(r, [(1, 2), (2, 3)]);
    }

    #[test]
    fn front_matter_errors_come_first() {
        let e = render("---\ntitle: x\npie\n\"a\" : 1", &Options::default()).unwrap_err();
        let Error::Parse { diagnostics } = e else {
            panic!("{e:?}")
        };
        assert_eq!(diagnostics[0].code, "UNCLOSED_FRONT_MATTER");
    }

    #[cfg(feature = "pie")]
    #[test]
    fn config_in_the_source_applies() {
        let plain = render("pie\n\"a\" : 1", &Options::default()).unwrap();
        let src = "---\nconfig:\n  theme: forest\n  pie:\n    textPosition: 0.5\n---\n%%{init: {\"securityLevel\": \"loose\", \"look\": \"x\"}}%%\n%%{wrap}%%\n%%{other}%%\npie\n\"a\" : 1";
        let r = render_with_warnings(src, &Options::default()).unwrap();
        let codes: Vec<&str> = r.warnings.iter().map(|w| w.code.as_str()).collect();
        // Secure keys are stripped before `look` (13.0.0), so they warn first.
        assert_eq!(codes, ["CONFIG_SECURE_KEY", "LOOK_REMOVED"]);
        assert_eq!(
            &src[r.warnings[0].range.start..r.warnings[0].range.end],
            "%%{init: {\"securityLevel\": \"loose\", \"look\": \"x\"}}%%"
        );
        assert_ne!(r.svg, plain);
        // The source's config is merged over the options: its theme beats theirs, and the
        // keys it does not set stay.
        let o = Options::from_json(r#"{"theme":"dark","pie":{"legendPosition":"top"}}"#).unwrap();
        let forest_top = Options::from_json(
            r#"{"theme":"forest","pie":{"legendPosition":"top","textPosition":0.5}}"#,
        )
        .unwrap();
        assert_eq!(
            render(src, &o).unwrap(),
            render("pie\n\"a\" : 1", &forest_top).unwrap()
        );
        // A section that is not an object is the defaults.
        let o = Options::from_json(r#"{"pie":{"textPosition":0.2}}"#).unwrap();
        assert_eq!(
            render("%%{init: {\"pie\": 5}}%%\npie\n\"a\" : 1", &o).unwrap(),
            plain
        );
    }

    #[cfg(feature = "flowchart")]
    #[test]
    fn layouts_naiad_does_not_have_warn() {
        let codes = |src: &str, json: &str| -> Vec<String> {
            render_with_warnings(src, &Options::from_json(json).unwrap())
                .unwrap()
                .warnings
                .into_iter()
                .map(|w| w.code)
                .collect()
        };
        assert!(codes("flowchart TD\n  A", "{}").is_empty());
        assert_eq!(codes("flowchart-elk TD\n  A", "{}"), ["ELK_NOT_INSTALLED"]);
        assert!(codes("flowchart-elk TD\n  A", r#"{"layout":"dagre"}"#).is_empty());
        assert!(codes("flowchart TD\n  A", r#"{"layout":"compass"}"#).is_empty());
        assert_eq!(
            codes("flowchart TD\n  A", r#"{"layout":"tidy"}"#),
            ["LAYOUT_UNKNOWN"]
        );
        assert_eq!(
            codes(
                "---\nconfig:\n  layout: elk.stress\n---\nflowchart TD\n  A",
                "{}"
            ),
            ["ELK_NOT_INSTALLED"]
        );
        assert_eq!(
            codes(
                "%%{init: {\"flowchart\": {\"layout\": \"x\"}, \"layout\": \"elk\"}}%%\nflowchart TD\n  A",
                "{}"
            ),
            ["LAYOUT_UNKNOWN"]
        );
        // Diagrams without a graph layout do not read it.
        #[cfg(feature = "pie")]
        assert!(codes("pie\n\"a\" : 1", r#"{"layout":"tidy"}"#).is_empty());
    }

    #[cfg(feature = "sequence")]
    #[test]
    fn the_wrap_directive_wraps_sequence_labels() {
        let src = "sequenceDiagram\n  A->>B: a message long enough to wrap at the width of a participant box";
        let plain = render(src, &Options::default()).unwrap();
        let wrapped = render(&format!("%%{{wrap}}%%\n{src}"), &Options::default()).unwrap();
        assert_ne!(plain, wrapped);
        let o = Options::from_json(r#"{"wrap":true}"#).unwrap();
        assert_eq!(render(src, &o).unwrap(), wrapped);
    }

    #[cfg(feature = "pie")]
    #[test]
    fn unknown_option_keys_are_warnings() {
        let o = Options::from_json(r#"{"pie":{"legendPositon":"top"},"flowchrt":{}}"#).unwrap();
        assert_eq!(o.unknown_keys(), ["pie.legendPositon", "flowchrt"]);
        let odd = Options::from_json(r#"{"pie":{"?x":1}}"#).unwrap();
        assert_eq!(odd.unknown_keys(), ["pie.?x"]);
        let r = render_with_warnings("pie\n\"a\" : 1", &o).unwrap();
        let codes: Vec<&str> = r.warnings.iter().map(|w| w.code.as_str()).collect();
        assert_eq!(codes, ["OPTION_UNKNOWN", "OPTION_UNKNOWN"]);
        assert!(r.warnings[0].message.contains("`pie.legendPositon`"));
        // Known keys and plain serde stay quiet.
        let o = Options::from_json(r#"{"id":"x","pie":{"legendPosition":"top"}}"#).unwrap();
        assert!(o.unknown_keys().is_empty());
        // Keys v13 removed are explained, not unknown.
        let o =
            Options::from_json(r#"{"themeCSS":".a{}","flowchart":{"htmlLabels":true}}"#).unwrap();
        let w = option_warnings(&o);
        let codes: Vec<_> = w.iter().map(|d| d.code.as_str()).collect();
        assert_eq!(codes, ["CONFIG_REMOVED_KEY", "CONFIG_REMOVED_KEY"]);
        assert!(
            w[0].message
                .starts_with("Config key \"themeCSS\" was removed in 13.0.0 and has no effect.")
        );
        assert!(w[1].message.contains("\"flowchart.htmlLabels\""));
        // A render reports them word for word as `Options::warnings` does, hint included once.
        let r = render_with_warnings("pie\n\"a\" : 1", &o).unwrap();
        assert_eq!(r.warnings, o.warnings());
        assert!(
            w[1].message
                .ends_with("register @mermaid-js/plugin-html-labels.")
        );
        assert_eq!(w[1].message.matches("plugin-html-labels").count(), 1);
        assert!(Options::from_json("{} x").is_err());
        assert!(Options::from_json(r#"{"id":1}"#).is_err());
        // Config sections read any value, as upstream does.
        assert!(Options::from_json(r#"{"pie":{"legendPosition":1}}"#).is_ok());
    }

    #[cfg(feature = "flowchart")]
    #[test]
    fn flowchart_warnings_are_returned() {
        let r = render_with_warnings(
            "flowchart TD\n  A --> B\n  click A \"javascript:alert(1)\"\n  style B behavior:url",
            &Options::default(),
        )
        .unwrap();
        let codes: Vec<&str> = r.warnings.iter().map(|w| w.code.as_str()).collect();
        assert_eq!(codes, ["STYLE_PROPERTY_DROPPED", "URL_REFUSED"]);
        assert!(r.warnings.iter().all(|w| w.severity == Severity::Warning));
        assert!(!r.svg.contains("javascript"));
    }

    #[cfg(feature = "class")]
    #[test]
    fn class_options_read_leniently() {
        use naiad_core::config::ConfigLength::Refused;
        use serde_json::json;
        let o: Options = serde_json::from_str(r#"{"class":null}"#).unwrap();
        assert_eq!(o.class, naiad_class::ClassConfig::default());
        let o: Options = serde_json::from_str(
            r#"{"class":{"padding":"8px","nodeSpacing":-1,"rankSpacing":1e300,"useMaxWidth":null}}"#,
        )
        .unwrap();
        assert_eq!(o.class.padding, Refused(json!("8px")));
        assert_eq!(o.class.node_spacing, Refused(json!(-1)));
        assert_eq!(o.class.rank_spacing, Refused(json!(1e300)));
        assert!(o.class.use_max_width);
    }

    #[cfg(feature = "state")]
    #[test]
    fn state_options_read_leniently() {
        use naiad_core::config::ConfigLength::Refused;
        use serde_json::json;
        let o: Options = serde_json::from_str(r#"{"state":null}"#).unwrap();
        assert_eq!(o.state, naiad_state::StateConfig::default());
        let o: Options = serde_json::from_str(
            r#"{"state":{"wrappingWidth":"60px","nodeSpacing":-1,"rankSpacing":1e300,"minNodeWidth":"x","useMaxWidth":null}}"#,
        )
        .unwrap();
        assert_eq!(o.state.wrapping_width, Refused(json!("60px")));
        assert_eq!(o.state.node_spacing, Refused(json!(-1)));
        assert_eq!(o.state.rank_spacing, Refused(json!(1e300)));
        assert_eq!(o.state.min_node_width, Refused(json!("x")));
        assert!(o.state.use_max_width);
    }

    /// Mermaid 13.0.0-alpha.2's config lengths: a refused length warns once per key and
    /// takes the default; a numeric string is taken.
    #[cfg(all(
        feature = "flowchart",
        feature = "class",
        feature = "state",
        feature = "er"
    ))]
    #[test]
    fn refused_config_lengths_warn_once_per_key() {
        let warnings = |src: &str, options: &str| -> Vec<String> {
            let o = Options::from_json(options).unwrap();
            render_with_warnings(src, &o)
                .unwrap()
                .warnings
                .into_iter()
                .filter(|w| w.code.ends_with("_CONFIG_IGNORED"))
                .map(|w| format!("{}: {}", w.code, w.message))
                .collect()
        };
        assert_eq!(
            warnings(
                "flowchart TD\n  A --> B\n  B --> C",
                r#"{"flowchart":{"diagramPadding":"8px","nodeSpacing":-1,"rankSpacing":"40"}}"#
            ),
            [
                "FLOWCHART_CONFIG_IGNORED: Ignored flowchart.nodeSpacing: it is not a number from 0 up to 10000; using 50",
                "FLOWCHART_CONFIG_IGNORED: Ignored flowchart.diagramPadding: it is not a number from 0 up to 10000; using 8",
            ]
        );
        assert_eq!(
            warnings(
                "classDiagram\n  A <|-- B",
                r#"{"class":{"padding":true,"diagramPadding":1e4}}"#
            ),
            [
                "CLASS_CONFIG_IGNORED: Ignored class.padding: it is not a number from 0 up to 10000; using the default",
                "CLASS_CONFIG_IGNORED: Ignored class.diagramPadding: it is not a number from 0 up to 10000; using 8",
            ]
        );
        assert_eq!(
            warnings(
                "stateDiagram-v2\n  [*] --> A",
                r#"{"state":{"rankSpacing":"wide"}}"#
            ),
            [
                "STATE_CONFIG_IGNORED: Ignored state.rankSpacing: it is not a number from 0 up to 10000; using the default"
            ]
        );
        assert_eq!(
            warnings(
                "erDiagram\n  A ||--o{ B : has",
                r#"{"er":{"entityPadding":"x","diagramPadding":[1]}}"#
            ),
            [
                "ER_CONFIG_IGNORED: Ignored er.entityPadding: it is not a number from 0 up to 10000; using 15",
                "ER_CONFIG_IGNORED: Ignored er.diagramPadding: it is not a number from 0 up to 10000; using 20",
            ]
        );
    }

    #[cfg(feature = "er")]
    #[test]
    fn er_options_read_leniently() {
        use naiad_core::config::ConfigLength::{Refused, Unset};
        use serde_json::json;
        let o: Options = serde_json::from_str(r#"{"er":null}"#).unwrap();
        assert_eq!(o.er, naiad_er::ErConfig::default());
        assert_eq!(o.er.node_spacing, Unset);
        let o: Options = serde_json::from_str(
            r#"{"er":{"entityPadding":"5px","nodeSpacing":-1,"rankSpacing":1e300,"minEntityWidth":"x","diagramPadding":null,"useMaxWidth":null}}"#,
        )
        .unwrap();
        assert_eq!(o.er.entity_padding, Refused(json!("5px")));
        assert_eq!(o.er.node_spacing, Refused(json!(-1)));
        assert_eq!(o.er.rank_spacing, Refused(json!(1e300)));
        assert_eq!(o.er.min_entity_width, Refused(json!("x")));
        assert_eq!(o.er.diagram_padding, Unset);
        assert!(o.er.use_max_width);
    }

    #[cfg(feature = "journey")]
    #[test]
    fn journey_options_read_leniently() {
        use naiad_journey::Length;
        let o: Options = serde_json::from_str(r#"{"journey":null,"timeline":null}"#).unwrap();
        assert_eq!(o.journey, naiad_journey::JourneyConfig::default());
        let o: Options = serde_json::from_str(
            r#"{"journey":{"width":"5px","height":-1,"taskMargin":1e300,"leftMargin":null,"useMaxWidth":null,"actorColours":"red","titleFontSize":12}}"#,
        )
        .unwrap();
        assert!(matches!(o.journey.width, Length::Refused(_)));
        assert!(matches!(o.journey.height, Length::Refused(_)));
        assert!(matches!(o.journey.task_margin, Length::Refused(_)));
        assert_eq!(o.journey.left_margin, Length::Px(150.0));
        assert_eq!(o.journey.actor_colours, None);
        assert_eq!(o.journey.title_font_size.as_deref(), Some("12"));
        assert!(o.journey.use_max_width);
    }

    #[cfg(feature = "quadrant")]
    #[test]
    fn quadrant_options_read_leniently() {
        let o: Options = serde_json::from_str(r#"{"quadrantChart":null}"#).unwrap();
        assert_eq!(
            o.quadrant_chart,
            naiad_quadrant::QuadrantChartConfig::default()
        );
        let o = Options::from_json(
            r#"{"quadrantChart":{"chartWidth":"300","chartHeight":-1,"xAxisPosition":"middle","pointRadius":1e308,"useMaxWidth":false}}"#,
        )
        .unwrap();
        let mut warnings = Vec::new();
        let r = o.quadrant_chart.resolve(&mut warnings);
        assert_eq!(r.chart_width, 300.0);
        assert_eq!(r.chart_height, 500.0);
        assert!(!r.x_axis_bottom);
        assert_eq!(r.point_radius, 1e308);
        assert!(!o.quadrant_chart.use_max_width());
        assert_eq!(warnings.len(), 2);
        let svg = render(
            "quadrantChart\n  A: [0.5, 0.5]",
            &Options::from_json(r#"{"quadrantChart":{"chartWidth":1e308,"pointRadius":1e308}}"#)
                .unwrap(),
        )
        .unwrap();
        assert!(svg.starts_with("<svg"));
    }

    #[cfg(feature = "gantt")]
    #[test]
    fn gantt_charts_render_as_in_mermaid_v13() {
        let src = "gantt\n  dateFormat YYYY-MM-DD\n  Task :a1, 2024-01-01, 3d";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "gantt" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.starts_with("<svg"));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"gantt":{"barHeight":30,"nope":1}}"#).unwrap();
        assert_eq!(o.gantt.bar_height, Some(serde_json::json!(30)));
        assert_eq!(o.unknown_keys(), ["gantt.nope"]);
        // The chart follows the theme.
        let dark = render(src, &Options::from_json(r#"{"theme":"dark"}"#).unwrap()).unwrap();
        assert_ne!(dark, r.svg);
    }

    #[cfg(feature = "gitgraph")]
    #[test]
    fn git_graphs_render_as_in_mermaid_v13() {
        let src =
            "gitGraph\n  commit\n  branch develop\n  commit\n  checkout main\n  merge develop";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "gitGraph" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.starts_with("<svg"));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"gitGraph":{"rotateCommitLabel":false,"nope":1}}"#).unwrap();
        assert_eq!(
            o.git_graph.rotate_commit_label,
            Some(serde_json::json!(false))
        );
        assert_eq!(o.unknown_keys(), ["gitGraph.nope"]);
        let o = Options::from_json(r#"{"gitGraph":{"diagramPadding":"wide"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert_eq!(r.warnings[0].code, "GIT_CONFIG_IGNORED");
        let src = "---\nconfig:\n  gitGraph:\n    mainBranchName: trunk\n---\ngitGraph\n  commit\n  checkout trunk";
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(r.svg.contains("data-id=\"trunk\""), "{}", r.svg);
        let dark = render(
            "gitGraph\n  commit",
            &Options::from_json(r#"{"theme":"dark"}"#).unwrap(),
        )
        .unwrap();
        assert_ne!(
            dark,
            render("gitGraph\n  commit", &Options::default()).unwrap()
        );
    }

    #[cfg(feature = "xychart")]
    #[test]
    fn xy_charts_render_as_in_mermaid_v13() {
        let src = "xychart\n  x-axis [a, b, c]\n  bar [1, 3, 2]\n  line [2, 1, 3]";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "xychart" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.starts_with("<svg"));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"xyChart":{"width":900,"nope":1}}"#).unwrap();
        assert_eq!(o.xy_chart.width, Some(serde_json::json!(900)));
        assert_eq!(o.unknown_keys(), ["xyChart.nope"]);
        let o = Options::from_json(r#"{"xyChart":{"width":"wide"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert_eq!(r.warnings[0].code, "XYCHART_CONFIG_INVALID");
        let dark = render(src, &Options::from_json(r#"{"theme":"dark"}"#).unwrap()).unwrap();
        assert_ne!(dark, render(src, &Options::default()).unwrap());
    }

    #[cfg(feature = "packet")]
    #[test]
    fn packets_render_as_in_mermaid_v13() {
        let src = "packet\n  0-15: \"Source Port\"\n  16-31: \"Destination Port\"";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "packet" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.starts_with("<svg"));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"packet":{"bitsPerRow":16,"nope":1}}"#).unwrap();
        assert_eq!(o.packet.bits_per_row, Some(serde_json::json!(16)));
        assert_eq!(o.unknown_keys(), ["packet.nope"]);
        let o = Options::from_json(r#"{"packet":{"rowHeight":"tall"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert!(r.warnings.iter().any(|w| w.code == "PACKET_CONFIG_INVALID"));
        let src = format!("---\nconfig:\n  packet:\n    bitsPerRow: 8\n---\n{src}");
        let narrow = render(&src, &Options::default()).unwrap();
        assert!(narrow.contains("viewBox=\"0 0 258 "), "{narrow}");
        let text = render_ascii(&src, &Options::default()).unwrap();
        assert!(text.contains("Source Port"), "{text}");
    }

    #[cfg(feature = "radar")]
    #[test]
    fn radar_charts_render_as_in_mermaid_v13() {
        let src = "radar-beta\n  axis a, b, c\n  curve x{1, 2, 3}";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "radar" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.starts_with("<svg"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"radar":{"width":300,"nope":1}}"#).unwrap();
        assert_eq!(o.radar.width, Some(serde_json::json!(300)));
        assert_eq!(o.unknown_keys(), ["radar.nope"]);
        let o = Options::from_json(r#"{"radar":{"height":"tall"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert!(r.warnings.iter().any(|w| w.code == "RADAR_CONFIG_INVALID"));
        let src = format!("---\nconfig:\n  radar:\n    width: 200\n    height: 200\n---\n{src}");
        let r = render_with_warnings(&src, &Options::default()).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(r.svg.contains("viewBox=\"0 0 3"), "{}", r.svg);
    }

    #[cfg(feature = "treemap")]
    #[test]
    fn treemaps_render_as_in_mermaid_v13() {
        let src = "treemap\n\"Fruit\"\n  \"Apples\": 3\n  \"Pears\": 2";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "treemap" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.starts_with("<svg"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"treemap":{"padding":4,"nope":1}}"#).unwrap();
        assert_eq!(o.treemap.padding, Some(serde_json::json!(4)));
        assert_eq!(o.unknown_keys(), ["treemap.nope"]);
        let o = Options::from_json(r#"{"treemap":{"padding":"wide"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert!(
            r.warnings
                .iter()
                .any(|w| w.code == "TREEMAP_CONFIG_INVALID")
        );
        let src = format!("---\nconfig:\n  treemap:\n    nodeWidth: 30\n---\n{src}");
        let r = render_with_warnings(&src, &Options::default()).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(r.svg.contains("max-width:298px"), "{}", r.svg);
    }

    #[cfg(feature = "eventmodeling")]
    #[test]
    fn event_models_render_as_in_mermaid_v13() {
        let src = "eventmodeling\n  tf 01 ui Cart\n  tf 02 cmd AddItem\n  tf 03 evt ItemAdded";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "eventmodeling" && d.in_mermaid_v13 && d.supported())
        );
        assert_eq!(detect(src).unwrap(), "eventmodeling");
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains("aria-roledescription=\"eventmodeling\""));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"eventmodeling":{"padding":5,"nope":1}}"#).unwrap();
        assert_eq!(o.eventmodeling.padding(&mut Vec::new()), 5.0);
        assert_eq!(o.unknown_keys(), ["eventmodeling.nope"]);
        let o = Options::from_json(r#"{"eventmodeling":{"padding":"x"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert!(
            r.warnings
                .iter()
                .any(|w| w.code == "EVENTMODELING_CONFIG_INVALID")
        );
        let padded = format!("---\nconfig:\n  eventmodeling:\n    padding: 40\n---\n{src}");
        let r = render_with_warnings(&padded, &Options::default()).unwrap();
        assert!(r.svg.contains("viewBox=\"-40 -40 "), "{}", r.svg);
    }

    #[cfg(feature = "treeview")]
    #[test]
    fn tree_views_render_as_in_mermaid_v13() {
        let src = "treeView-beta\n  src/\n    main.rs\n  README.md";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "treeView" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.starts_with("<svg"));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"treeView":{"rowIndent":4,"nope":1}}"#).unwrap();
        assert_eq!(o.tree_view.options(None).row_indent, 4.0);
        assert_eq!(o.unknown_keys(), ["treeView.nope"]);
        let o = Options::from_json(r#"{"treeView":{"paddingX":"no"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert!(
            r.warnings
                .iter()
                .any(|w| w.code == "TREEVIEW_CONFIG_INVALID")
        );
        let src = format!(
            "---\nconfig:\n  treeView:\n    showIcons: true\n    extensionIcons:\n      rs: rust\n---\n{src}"
        );
        let r = render_with_warnings(&src, &Options::default()).unwrap();
        assert!(
            r.warnings.iter().all(|w| w.code != "CONFIG_UNKNOWN_KEY"),
            "{:?}",
            r.warnings
        );
        assert!(r.svg.contains("treeView-node-icon"), "{}", r.svg);
        assert!(r.warnings.iter().any(|w| w.code == "ICON_NOT_RENDERED"));
        let text = render_ascii("treeView-beta\n  src/\n    main.rs", &Options::default()).unwrap();
        assert_eq!(text, "src/\n└── main.rs");
    }

    #[cfg(feature = "c4")]
    #[test]
    fn c4_diagrams_render_as_in_mermaid_v13() {
        let src = "C4Context\nPerson(a, \"A\")\nSystem(b, \"B\")\nRel(a, b, \"Uses the system daily\", \"HTTPS\")\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "c4" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains("mermaid-c4"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"c4":{"width":300,"nope":1}}"#).unwrap();
        assert_eq!(o.c4.section["width"], 300);
        assert_eq!(o.unknown_keys(), ["c4.nope"]);
        let o = Options::from_json(r#"{"c4":{"person_bg_color":"x;y"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert!(r.warnings.iter().any(|w| w.code == "C4_COLOR_INVALID"));
        let with = format!("---\nconfig:\n  c4:\n    person_bg_color: \"#123456\"\n---\n{src}");
        let r = render_with_warnings(&with, &Options::default()).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(r.svg.contains("fill=\"#123456\""), "{}", r.svg);
        // The root `wrap` wraps relation labels too.
        let narrow = Options::from_json(r#"{"c4":{"width":80}}"#).unwrap();
        let plain = render(src, &narrow).unwrap();
        let wrapped = render(&format!("%%{{wrap}}%%\n{src}"), &narrow).unwrap();
        assert_ne!(plain, wrapped);
        let text = render_ascii(src, &Options::default()).unwrap();
        assert!(text.contains("[Person]"), "{text}");
    }

    #[cfg(feature = "mindmap")]
    #[test]
    fn mindmaps_render_as_in_mermaid_v13() {
        let src = "mindmap\n  root((Root))\n    A[One]\n    B(Two)\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "mindmap" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains("mermaid-mindmap"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"mindmap":{"padding":20,"nope":1}}"#).unwrap();
        assert_eq!(o.mindmap.padding, Some(serde_json::json!(20)));
        assert_eq!(o.unknown_keys(), ["mindmap.nope"]);
        let o = Options::from_json(r#"{"mindmap":{"padding":"no"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert!(
            r.warnings
                .iter()
                .any(|w| w.code == "MINDMAP_CONFIG_IGNORED")
        );
        // Front matter sets the section, and every key of it is in the key tree.
        let yaml: String = [
            "useMaxWidth",
            "colorBy",
            "padding",
            "maxNodeWidth",
            "layoutAlgorithm",
        ]
        .iter()
        .map(|k| format!("    {k}: null\n"))
        .collect();
        let with = format!("---\nconfig:\n  mindmap:\n{yaml}---\n{src}");
        let r = render_with_warnings(&with, &Options::default()).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let wide = format!("---\nconfig:\n  mindmap:\n    useMaxWidth: false\n---\n{src}");
        let r = render_with_warnings(&wide, &Options::default()).unwrap();
        assert!(!r.svg.contains("max-width"), "{}", r.svg);
        // The tree by default and for its aliases; the layered engine when asked for.
        let tree = render(src, &Options::default()).unwrap();
        for name in ["tree", "cose-bilkent", "tidy-tree", "elk", "x"] {
            // `tidy-tree` warns TIDY_TREE_NOT_INSTALLED and draws the tree.
            let o = Options::from_json(&format!(r#"{{"layout":"{name}"}}"#)).unwrap();
            assert_eq!(render(src, &o).unwrap(), tree, "{name}");
        }
        let o = Options::from_json(r#"{"layout":"layered"}"#).unwrap();
        assert_ne!(render(src, &o).unwrap(), tree);
        let o = Options::from_json(r#"{"layout":"elk"}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert_eq!(r.warnings[0].code, "ELK_NOT_INSTALLED");
        assert!(
            r.warnings[0]
                .message
                .ends_with("using the built-in tree engine.")
        );
    }

    #[cfg(feature = "sankey")]
    #[test]
    fn sankeys_render_as_in_mermaid_v13() {
        let src = "sankey\nA,B,10\nB,C,4\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "sankey" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains("mermaid-sankey"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"sankey":{"width":800,"nope":1}}"#).unwrap();
        assert_eq!(o.sankey.width, Some(serde_json::json!(800)));
        assert_eq!(o.unknown_keys(), ["sankey.nope"]);
        let o = Options::from_json(r#"{"sankey":{"showValues":"no"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert!(r.warnings.iter().any(|w| w.code == "SANKEY_CONFIG_INVALID"));
        let src = format!("---\nconfig:\n  sankey:\n    linkColor: \"#123456\"\n---\n{src}");
        let r = render_with_warnings(&src, &Options::default()).unwrap();
        assert!(
            r.warnings.iter().all(|w| w.code != "CONFIG_UNKNOWN_KEY"),
            "{:?}",
            r.warnings
        );
        assert!(r.svg.contains("stroke=\"#123456\""), "{}", r.svg);
        // A cycle is an error, as upstream decided.
        assert!(matches!(
            render("sankey\nA,B,1\nB,A,1\n", &Options::default()),
            Err(Error::Parse { .. })
        ));
    }

    #[cfg(feature = "block")]
    #[test]
    fn blocks_render_as_in_mermaid_v13() {
        let src = "block-beta\ncolumns 2\na[\"Tea\"] b\na --> b\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "block" && d.in_mermaid_v13 && d.supported())
        );
        assert_eq!(detect(src).unwrap(), "block");
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(
            r.svg.contains("aria-roledescription=\"block\""),
            "{}",
            r.svg
        );
        assert!(r.svg.contains("Tea"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(
            render_ascii(src, &Options::default())
                .unwrap()
                .contains("Tea")
        );
        let o = Options::from_json(r#"{"block":{"padding":20,"nope":1}}"#).unwrap();
        assert_eq!(o.block.padding, Some(serde_json::json!(20)));
        assert_eq!(o.unknown_keys(), ["block.nope"]);
        // Front matter sets the section, and a padding changes the layout.
        let padded = format!("---\nconfig:\n  block:\n    padding: 30\n---\n{src}");
        let r = render_with_warnings(&padded, &Options::default()).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert_ne!(r.svg, render(src, &Options::default()).unwrap());
        let wide = format!("---\nconfig:\n  block:\n    padding: x\n---\n{src}");
        let r = render_with_warnings(&wide, &Options::default()).unwrap();
        assert_eq!(r.warnings[0].code, "BLOCK_CONFIG_INVALID");
    }

    #[cfg(feature = "architecture")]
    #[test]
    fn architectures_render_as_in_mermaid_v13() {
        let src =
            "architecture-beta\n  service a(server)[A]\n  service b(database)[B]\n  a:R --> L:b\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "architecture" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains("mermaid-architecture"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"architecture":{"iconSize":60,"nope":1}}"#).unwrap();
        assert_eq!(
            o.architecture.icon_size,
            naiad_core::config::ConfigLength::Px(60.0)
        );
        assert_eq!(o.unknown_keys(), ["architecture.nope"]);
        let o = Options::from_json(r#"{"architecture":{"padding":"wide"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert!(
            r.warnings
                .iter()
                .any(|w| w.code == "ARCHITECTURE_CONFIG_IGNORED")
        );
        let src2 = format!("---\nconfig:\n  architecture:\n    iconSize: 50\n---\n{src}");
        let r = render_with_warnings(&src2, &Options::default()).unwrap();
        assert!(
            r.warnings.iter().all(|w| w.code != "CONFIG_UNKNOWN_KEY"),
            "{:?}",
            r.warnings
        );
        assert!(r.svg.contains("scale(0.63,0.63)"), "{}", r.svg);
        // `layered` lays it out with the layered engine; other names warn and use `compass`.
        let o = Options::from_json(r#"{"layout":"layered"}"#).unwrap();
        let layered = render_with_warnings(src, &o).unwrap();
        // Since alpha.4 the layered engine warns that it ignores the sides edges name.
        let codes: Vec<_> = layered.warnings.iter().map(|w| &*w.code).collect();
        assert_eq!(codes, ["ARCHITECTURE_PLACEMENT_IGNORED"]);
        let o = Options::from_json(r#"{"layout":"tidy"}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert_eq!(r.warnings[0].code, "LAYOUT_UNKNOWN");
        assert!(
            r.warnings[0]
                .message
                .ends_with("using the built-in compass engine.")
        );
        // Every config key is in the key tree.
        let all = r#"{"useMaxWidth":true,"padding":40,"iconSize":80,"fontSize":16,"randomize":false,"nodeSeparation":75,"idealEdgeLengthMultiplier":1.5,"edgeElasticity":0.45,"numIter":2500,"seed":1}"#;
        let config: naiad_architecture::ArchitectureConfig = serde_json::from_str(all).unwrap();
        let keys = serde_json::to_value(config).unwrap();
        let keys = keys.as_object().unwrap();
        let yaml: String = keys.keys().map(|k| format!("    {k}: null\n")).collect();
        let src = format!("---\nconfig:\n  architecture:\n{yaml}---\n{src}");
        let r = render_with_warnings(&src, &Options::default()).unwrap();
        assert_eq!(keys.len(), 10);
        assert!(
            r.warnings.iter().all(|w| w.code != "CONFIG_UNKNOWN_KEY"),
            "{:?}",
            r.warnings
        );
    }

    #[cfg(feature = "requirement")]
    #[test]
    fn requirements_render_as_in_mermaid_v13() {
        let src = "requirementDiagram\nrequirement r {\nid: 1\n}\nelement e {\ntype: t\n}\ne - satisfies -> r\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "requirement" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains("mermaid-requirement"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(
            r#"{"requirement":{"useMaxWidth":false,"rect_fill":"red","nope":1}}"#,
        )
        .unwrap();
        assert!(!o.requirement.use_max_width);
        assert_eq!(o.unknown_keys(), ["requirement.nope"]);
        // Every config key is in the key tree.
        let all = r##"{"useMaxWidth":true,"rect_fill":"#f9f9f9","text_color":"#333","rect_border_size":"0.5px","rect_border_color":"#bbb","rect_min_width":200,"rect_min_height":200,"fontSize":14,"rect_padding":10,"line_height":20,"curve":"linear"}"##;
        let config: naiad_requirement::RequirementConfig = serde_json::from_str(all).unwrap();
        let keys = serde_json::to_value(config).unwrap();
        let keys = keys.as_object().unwrap();
        let yaml: String = keys.keys().map(|k| format!("    {k}: null\n")).collect();
        let src = format!("---\ntitle: T\nconfig:\n  requirement:\n{yaml}---\n{src}");
        let r = render_with_warnings(&src, &Options::default()).unwrap();
        assert_eq!(keys.len(), 11);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(r.svg.contains(">T</text>"), "{}", r.svg);
    }

    #[cfg(feature = "timeline")]
    #[test]
    fn root_font_size_reaches_timelines() {
        let o = Options::from_json(r#"{"fontSize":null}"#).unwrap();
        assert_eq!(o.font_size, None);
        assert!(o.unknown_keys().is_empty());
        let src = "timeline\n  2002 : a";
        let warned = |json: &str| {
            render_with_warnings(src, &Options::from_json(json).unwrap())
                .unwrap()
                .warnings
                .iter()
                .any(|w| w.code == "TIMELINE_CONFIG_IGNORED")
        };
        assert!(!warned(r#"{"fontSize":24}"#));
        assert!(warned(r#"{"fontSize":"20"}"#));
        assert!(warned(r#"{"fontSize":-1}"#));
        let plain = render(src, &Options::default()).unwrap();
        let bigger = render(src, &Options::from_json(r#"{"fontSize":40}"#).unwrap()).unwrap();
        assert_ne!(plain, bigger);
    }

    #[cfg(feature = "cynefin")]
    #[test]
    fn cynefins_render_as_in_mermaid_v13() {
        let src = "cynefin-beta\n  complex\n    \"New market\"\n  chaotic --> complex\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "cynefin" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains("New market"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"cynefin":{"width":500,"nope":1}}"#).unwrap();
        assert_eq!(o.cynefin.width, Some(serde_json::json!(500)));
        assert_eq!(o.unknown_keys(), ["cynefin.nope"]);
        let o = Options::from_json(r#"{"cynefin":{"width":"wide"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert!(
            r.warnings
                .iter()
                .any(|w| w.code == "CYNEFIN_CONFIG_INVALID")
        );
        let src = format!("---\nconfig:\n  cynefin:\n    seed: 7\n    width: 400\n---\n{src}");
        let r = render_with_warnings(&src, &Options::default()).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(r.svg.contains("max-width:480px"), "{}", r.svg);
    }

    #[cfg(feature = "ishikawa")]
    #[test]
    fn ishikawas_render_as_in_mermaid_v13() {
        let src = "ishikawa\nLate delivery\n  People\n    Training\n  Process\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "ishikawa" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains(">Training</text>"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"ishikawa":{"diagramPadding":5,"nope":1}}"#).unwrap();
        assert_eq!(o.ishikawa.diagram_padding(), 5.0);
        assert_eq!(o.unknown_keys(), ["ishikawa.nope"]);
        // Front matter sets the padding.
        let padded = format!("---\nconfig:\n  ishikawa:\n    diagramPadding: 0\n---\n{src}");
        let r = render_with_warnings(&padded, &Options::default()).unwrap();
        assert!(r.svg.contains("viewBox=\"-1"), "{}", r.svg);
        let text = render_ascii(src, &Options::default()).unwrap();
        assert!(text.contains("Training"), "{text}");
    }

    #[cfg(feature = "venn")]
    #[test]
    fn venns_render_as_in_mermaid_v13() {
        let src = "venn-beta\n  set A[\"Apples\"]:10\n  set B:8\n  union A,B[\"Both\"]:3\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "venn" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains(">Both</text>"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"venn":{"width":400,"nope":1}}"#).unwrap();
        assert_eq!(o.venn.width, Some(serde_json::json!(400)));
        assert_eq!(o.unknown_keys(), ["venn.nope"]);
        // Front matter sets the size.
        let sized = format!("---\nconfig:\n  venn:\n    width: 400\n    height: 300\n---\n{src}");
        let r = render_with_warnings(&sized, &Options::default()).unwrap();
        assert!(r.svg.contains("viewBox=\"0 0 400 300\""), "{}", r.svg);
    }

    #[cfg(feature = "json")]
    #[test]
    fn json_diagrams_render_as_in_mermaid_v13() {
        let src = "json\n{\"name\":\"naiad\",\"tags\":[\"a\"]}\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "json" && d.in_mermaid_v13 && d.supported())
        );
        assert_eq!(detect(src).unwrap(), "json");
        assert_eq!(detect("json-beta\n{}").unwrap(), "json");
        assert_eq!(detect("jsonx\n{}"), None);
        assert_eq!(detect("yaml\nname: naiad").unwrap(), "json");
        assert_eq!(detect("yaml-beta\na: 1").unwrap(), "json");
        assert_eq!(detect("yaml-x\na: 1"), None);
        let yaml = render_with_warnings("yaml\nname: naiad\n", &Options::default()).unwrap();
        assert!(yaml.svg.contains(">naiad</text>"), "{}", yaml.svg);
        assert!(yaml.warnings.is_empty(), "{:?}", yaml.warnings);
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains(">naiad</text>"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"json":{"collapseDepth":1,"nope":1}}"#).unwrap();
        assert_eq!(o.json.collapse_depth, Some(serde_json::json!(1)));
        assert_eq!(o.unknown_keys(), ["json.nope"]);
        let text = render_ascii(src, &Options::default()).unwrap();
        assert!(text.contains("naiad"), "{text}");
    }

    #[cfg(feature = "zenuml")]
    #[test]
    fn zenuml_diagrams_render_as_in_mermaid_v13() {
        let src = "zenuml\nAlice->Bob: Hello\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "zenuml" && d.in_mermaid_v13 && d.supported())
        );
        assert_eq!(detect(src).unwrap(), "zenuml");
        assert_eq!(detect("zenuml-beta\nA->B: x"), None);
        assert_eq!(detect("zenumlx\nA->B: x"), None);
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains(">Alice</text>"), "{}", r.svg);
        assert!(r.svg.contains(">Hello</text>"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"zenuml":{"actorMargin":80,"nope":1}}"#).unwrap();
        assert_eq!(o.zenuml.actor_margin, Some(serde_json::json!(80)));
        assert_eq!(o.unknown_keys(), ["zenuml.nope"]);
    }

    #[cfg(feature = "wardley")]
    #[test]
    fn wardleys_render_as_in_mermaid_v13() {
        let src =
            "wardley-beta\n  anchor User [0.95, 0.6]\n  component Tea [0.6, 0.8]\n  User -> Tea\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "wardley" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains(">Tea</text>"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"wardley-beta":{"width":400,"nope":1}}"#).unwrap();
        assert_eq!(o.wardley.width, Some(serde_json::json!(400)));
        assert_eq!(o.unknown_keys(), ["wardley-beta.nope"]);
        // Front matter sets the size, and an init directive's `config` goes to the section.
        let sized =
            format!("---\nconfig:\n  wardley-beta:\n    width: 400\n    height: 300\n---\n{src}");
        let r = render_with_warnings(&sized, &Options::default()).unwrap();
        assert!(r.svg.contains("viewBox=\"0 0 400 300\""), "{}", r.svg);
        let init = format!("%%{{init: {{\"config\": {{\"width\": 500}}}}}}%%\n{src}");
        let r = render_with_warnings(&init, &Options::default()).unwrap();
        assert!(r.svg.contains("viewBox=\"0 0 500 600\""), "{}", r.svg);
    }

    #[cfg(feature = "railroad")]
    #[test]
    fn railroads_render_as_in_mermaid_v13() {
        for (id, src) in [
            ("railroad", "railroad-beta\nx = terminal(\"Tea\");\n"),
            ("railroadEbnf", "railroad-ebnf-beta\nx = \"Tea\" ;\n"),
            ("railroadAbnf", "railroad-abnf-beta\nx = \"Tea\" ;\n"),
            ("railroadPeg", "railroad-peg-beta\nx <- \"Tea\" ;\n"),
        ] {
            assert!(
                DIAGRAMS
                    .iter()
                    .any(|d| d.id == id && d.in_mermaid_v13 && d.supported())
            );
            assert_eq!(detect(src).unwrap(), id);
            let r = render_with_warnings(src, &Options::default()).unwrap();
            assert!(r.svg.contains(">Tea</text>"), "{}", r.svg);
            assert!(r.svg.contains(&format!("aria-roledescription=\"{id}\"")));
            assert!(r.warnings.is_empty(), "{:?}", r.warnings);
            assert!(
                render_ascii(src, &Options::default())
                    .unwrap()
                    .contains("Tea")
            );
        }
        let o = Options::from_json(r#"{"railroad":{"padding":4,"nope":1}}"#).unwrap();
        assert_eq!(o.railroad.padding, Some(serde_json::json!(4)));
        assert_eq!(o.unknown_keys(), ["railroad.nope"]);
        // Front matter sets the section, which every notation reads.
        let src =
            "---\nconfig:\n  railroad:\n    arcRadius: 0\n---\nrailroad-ebnf-beta\nx = [ y ] ;\n";
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains("A0,0 0 0,"), "{}", r.svg);
        let src = "---\nconfig:\n  railroad:\n    padding: x\n---\nrailroad-beta\n";
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert_eq!(r.warnings[0].code, "RAILROAD_CONFIG_INVALID");
    }

    #[cfg(feature = "usecase")]
    #[test]
    fn use_cases_render_as_in_mermaid_v13() {
        let src = "usecase-beta\nactor Clerk\nClerk --> Refund\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "usecase" && d.in_mermaid_v13 && d.supported())
        );
        assert_eq!(detect(src).unwrap(), "usecase");
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.contains(">Refund</text>"), "{}", r.svg);
        assert!(r.svg.contains("aria-roledescription=\"usecase\""));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(
            render_ascii(src, &Options::default())
                .unwrap()
                .contains("Refund")
        );
        let o =
            Options::from_json(r#"{"usecase":{"nodeSpacing":4,"look":"neo","nope":1}}"#).unwrap();
        assert_eq!(o.usecase.node_spacing, Some(serde_json::json!(4)));
        assert_eq!(o.unknown_keys(), ["usecase.nope"]);
        // Front matter sets the section too.
        let src = "---\nconfig:\n  usecase:\n    diagramPadding: 0\n---\nusecase-beta\nactor A\n";
        let wide = render_with_warnings("usecase-beta\nactor A\n", &Options::default()).unwrap();
        let tight = render_with_warnings(src, &Options::default()).unwrap();
        assert_ne!(wide.svg, tight.svg);
        let src = "---\nconfig:\n  usecase:\n    nodeSpacing: x\n---\nusecase-beta\nactor A\n";
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert_eq!(r.warnings[0].code, "USECASE_CONFIG_IGNORED");
    }

    #[cfg(feature = "flowchart")]
    #[test]
    fn swimlanes_are_flowcharts_on_the_swimlane_layout() {
        let src = "swimlane-beta LR\n  subgraph A[Sales]\n    a --> b\n  end\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "swimlane" && d.in_mermaid_v13 && d.supported())
        );
        assert_eq!(detect(src).unwrap(), "swimlane");
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(
            r.svg.contains("aria-roledescription=\"flowchart\""),
            "{}",
            r.svg
        );
        assert!(r.svg.contains("cluster swimlane"), "{}", r.svg);
        assert!(r.svg.contains(">Sales<"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let flowchart = "---\nconfig:\n  layout: swimlane\n---\nflowchart LR\n  subgraph A[Sales]\n    a --> b\n  end\n";
        assert_eq!(render(flowchart, &Options::default()).unwrap(), r.svg);
        let o = Options::from_json(r#"{"swimlane":{"lineHops":"gap","nope":1}}"#).unwrap();
        assert_eq!(o.unknown_keys(), ["swimlane.nope"]);
        // The swimlane section's `useMaxWidth` beats the flowchart section's.
        let fixed = "---\nconfig:\n  swimlane:\n    useMaxWidth: false\n---\n";
        let r = render(&format!("{fixed}{src}"), &Options::default()).unwrap();
        assert!(!r.contains("max-width"), "{r}");
        // Text output lays out with the layered engine and says so.
        let text = render_ascii_with_warnings(src, &Options::default()).unwrap();
        assert_eq!(text.warnings[0].code, "ASCII_DROPPED");
    }

    /// A fuzz finding: a long cycle beside two chains took minutes to route. Past the
    /// swimlane engine's limit the layout fails at once; just below it, a render stays quick.
    #[cfg(feature = "flowchart")]
    #[test]
    fn swimlane_layouts_past_the_limit_fail_fast() {
        use std::fmt::Write as _;
        let graph = |cycle: usize, chain: usize| {
            let mut src = String::from("swimlane-beta LR\n");
            for i in 0..cycle {
                writeln!(src, "n{i} --> n{}", i + 1).unwrap();
            }
            writeln!(src, "n{cycle} --> n2").unwrap();
            for i in 0..chain {
                writeln!(src, "b{i} --> b{}", i + 1).unwrap();
            }
            src.push_str("x --> y\n");
            src
        };
        let start = std::time::Instant::now();
        match render(&graph(150, 80), &Options::default()) {
            Err(Error::Parse { diagnostics }) => {
                assert_eq!(diagnostics[0].code, "LAYOUT_FAILED", "{diagnostics:?}");
            }
            other => panic!("{other:?}"),
        }
        render(&graph(40, 20), &Options::default()).unwrap();
        assert!(start.elapsed() < std::time::Duration::from_secs(10));
    }

    #[cfg(feature = "agentflow")]
    #[test]
    fn agentflows_render() {
        let src = "agentflow-beta\n  flow plan[Plan]\n    a[Ask] --> b[Answer]\n  end\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "agentflow" && d.in_mermaid_v13 && d.supported())
        );
        assert_eq!(detect(src).unwrap(), "agentflow");
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(
            r.svg.contains("aria-roledescription=\"agentflow\""),
            "{}",
            r.svg
        );
        assert!(r.svg.contains(">Plan<"), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(
            r#"{"agentflow":{"nodeSpacing":90,"nope":1},"flowchart":{"subGraphTitleMargin":{"top":4}}}"#,
        )
        .unwrap();
        assert_eq!(o.unknown_keys(), ["agentflow.nope"]);
        let c = agentflow_config(&o);
        assert_eq!(c.section.node_spacing, Some(serde_json::json!(90)));
        assert_eq!(c.curve, None);
        assert_eq!(c.title_margin, Some(serde_json::json!({"top": 4})));
        // Front matter sets the section too.
        let padded = format!("---\nconfig:\n  agentflow:\n    diagramPadding: 40\n---\n{src}");
        let wide = render_with_warnings(&padded, &Options::default()).unwrap();
        assert_ne!(wide.svg, r.svg);
    }

    #[cfg(feature = "info")]
    #[test]
    fn infos_print_the_mermaid_version() {
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "info" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings("info showInfo\n", &Options::default()).unwrap();
        let version = format!(">v{UPSTREAM_MERMAID_VERSION}</text>");
        assert!(r.svg.contains(&version), "{}", r.svg);
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(matches!(
            render("info\nnope", &Options::default()),
            Err(Error::Parse { .. })
        ));
    }

    #[cfg(feature = "kanban")]
    #[test]
    fn kanbans_render_as_in_mermaid_v13() {
        let src = "kanban\n  todo[To do]\n    a[Write docs]@{ ticket: 7 }\n";
        assert!(
            DIAGRAMS
                .iter()
                .any(|d| d.id == "kanban" && d.in_mermaid_v13 && d.supported())
        );
        let r = render_with_warnings(src, &Options::default()).unwrap();
        assert!(r.svg.starts_with("<svg"));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let o = Options::from_json(r#"{"kanban":{"sectionWidth":300,"nope":1}}"#).unwrap();
        assert_eq!(o.kanban.section_width, Some(serde_json::json!(300)));
        assert_eq!(o.unknown_keys(), ["kanban.nope"]);
        let o = Options::from_json(r#"{"kanban":{"sectionWidth":"wide"}}"#).unwrap();
        let r = render_with_warnings(src, &o).unwrap();
        assert!(r.warnings.iter().any(|w| w.code == "KANBAN_CONFIG_IGNORED"));
        let src = format!(
            "---\nconfig:\n  kanban:\n    ticketBaseUrl: \"https://t.example/#TICKET#\"\n---\n{src}"
        );
        let r = render_with_warnings(&src, &Options::default()).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        assert!(r.svg.contains("href=\"https://t.example/7\""), "{}", r.svg);
        let text = render_ascii(&src, &Options::default()).unwrap();
        assert!(text.contains("To do"), "{text}");
    }

    #[test]
    fn theme_options_read_as_upstream_merges_them() {
        assert!(Options::default().theme_config().inline.is_some());
        // Every render has its own inline-span state; compare the rest.
        let config = |json: &str| ThemeConfig {
            inline: None,
            ..Options::from_json(json).unwrap().theme_config()
        };
        assert_eq!(config("{}"), ThemeConfig::default());
        let c = config(r#"{"theme":5,"themeVariables":"x"}"#);
        assert_eq!(c, ThemeConfig::default());
        let c = config(
            r#"{"theme":"dark","fontFamily":"mono","themeVariables":{"fontFamily":null,"pie1":"red"}}"#,
        );
        assert_eq!(c.theme.as_deref(), Some("dark"));
        // A `null` fontFamily variable keeps the root one out, as upstream's snapshot reads it.
        assert_eq!(c.variables.unwrap().keys().collect::<Vec<_>>(), ["pie1"]);
        let c = config(r#"{"fontFamily":"mono","themeVariables":{"pie1":"red"}}"#);
        let vars = c.variables.unwrap();
        assert_eq!(vars.keys().collect::<Vec<_>>(), ["pie1", "fontFamily"]);
        assert_eq!(vars["fontFamily"], "mono");
        let c = config(r#"{"fontFamily":"mono","themeVariables":{"fontFamily":"serif"}}"#);
        assert_eq!(c.variables.unwrap()["fontFamily"], "serif");
        assert!(
            Options::from_json(r#"{"themeVariables":{"anything":1}}"#)
                .unwrap()
                .unknown_keys()
                .is_empty()
        );
    }

    #[cfg(feature = "timeline")]
    #[test]
    fn timeline_options_read_leniently() {
        use naiad_timeline::Length;
        let o: Options = serde_json::from_str(r#"{"timeline":null}"#).unwrap();
        assert_eq!(o.timeline, naiad_timeline::TimelineConfig::default());
        let o: Options = serde_json::from_str(
            r#"{"timeline":{"padding":"5","leftMargin":-1,"useMaxWidth":null,"disableMulticolor":"yes"}}"#,
        )
        .unwrap();
        assert!(matches!(o.timeline.padding, Length::Refused(_)));
        assert!(matches!(o.timeline.left_margin, Length::Refused(_)));
        assert!(o.timeline.use_max_width);
        assert!(!o.timeline.disable_multicolor);
        let o: Options =
            serde_json::from_str(r#"{"timeline":{"padding":0,"leftMargin":null}}"#).unwrap();
        assert_eq!(o.timeline.padding, Length::Px(0.0));
        assert_eq!(o.timeline.left_margin, Length::Unset);
    }

    #[cfg(feature = "flowchart")]
    #[test]
    fn null_flowchart_options_mean_the_defaults() {
        let o: Options = serde_json::from_str(
            r#"{"flowchart":{"curve":null,"minNodeWidth":null,"useMaxWidth":null}}"#,
        )
        .unwrap();
        assert_eq!(o.flowchart, naiad_flowchart::FlowchartConfig::default());
        let o: Options = serde_json::from_str(r#"{"flowchart":{"curve":"linear"}}"#).unwrap();
        assert_eq!(o.flowchart.curve.as_deref(), Some("linear"));
        assert_eq!(
            o.flowchart.node_spacing,
            naiad_core::config::ConfigLength::Unset
        );
    }

    #[cfg(feature = "pie")]
    #[test]
    fn errors_are_json() {
        let e = render("pie\n\"a\" : -1", &Options::default()).unwrap_err();
        let json = serde_json::to_value(&e).unwrap();
        assert_eq!(json["kind"], "parse");
        assert_eq!(json["diagnostics"][0]["code"], "PIE_NEGATIVE_VALUE");
    }

    fn error_codes<T: std::fmt::Debug>(r: Result<T, Error>) -> Vec<String> {
        match r {
            Err(Error::Parse { diagnostics }) => diagnostics.into_iter().map(|d| d.code).collect(),
            other => panic!("expected a parse error, got {other:?}"),
        }
    }

    #[test]
    fn limits_read_and_write_json() {
        let o = Options::from_json(
            r#"{"maxTextSize": 10, "maxEdges": null, "limits": {"maxNodes": 3, "maxDepth": null}}"#,
        )
        .unwrap();
        assert!(o.unknown_keys().is_empty());
        let limits = o.resolved_limits();
        assert_eq!(limits.max_source_length, 10.0);
        assert_eq!(limits.max_edges, f64::INFINITY);
        assert_eq!(limits.max_nodes, 3.0);
        assert_eq!(limits.max_depth, f64::INFINITY);
        assert_eq!(limits.max_output_length, DEFAULT_LIMITS.max_output_length);
        // No limit writes `null`, which reads back as no limit.
        let json = serde_json::to_value(&o).unwrap();
        assert_eq!(json["maxEdges"], serde_json::Value::Null);
        assert_eq!(Options::from_json_value(json).unwrap(), o);
        // `limits: null` is the defaults, as upstream reads a missing `limits`.
        let o = Options::from_json(r#"{"limits": null}"#).unwrap();
        assert_eq!(o.resolved_limits(), DEFAULT_LIMITS);
        for bad in [
            r#"{"limits": {"maxEdges": -1}}"#,
            r#"{"limits": {"maxEdges": "5"}}"#,
            r#"{"maxTextSize": true}"#,
            r#"{"limits": 5}"#,
        ] {
            assert!(Options::from_json(bad).is_err(), "{bad}");
        }
        assert_eq!(
            Options::from_json(r#"{"limits": {"maxWidth": 5}}"#)
                .unwrap()
                .unknown_keys(),
            ["limits.maxWidth"]
        );
    }

    #[cfg(feature = "pie")]
    #[test]
    fn the_source_limit_comes_first() {
        let o = Options::from_json(r#"{"maxTextSize": 5}"#).unwrap();
        // Before preprocessing: unclosed front matter or an unknown type do not matter.
        for src in ["pie\n\"a\" : 1", "---\nunclosed", "not a diagram at all"] {
            assert_eq!(error_codes(render_with_warnings(src, &o)), ["SOURCE_LIMIT"]);
            assert_eq!(
                error_codes(render_ascii_with_warnings(src, &o)),
                ["SOURCE_LIMIT"]
            );
        }
        #[cfg(feature = "raster")]
        assert_eq!(
            error_codes(render_image("pie\n\"a\" : 1", &o, ImageFormat::Png)),
            ["SOURCE_LIMIT"]
        );
        // The default: 50,000 UTF-16 code units.
        let long = format!("pie\n%% {}\n\"a\" : 1", "é".repeat(50_000));
        let r = render(&long, &Options::default());
        assert_eq!(error_codes(r), ["SOURCE_LIMIT"]);
        let none = Options::from_json(r#"{"limits": {"maxSourceLength": null}}"#).unwrap();
        assert!(render(&long, &none).is_ok());
    }

    #[cfg(feature = "flowchart")]
    #[test]
    fn diagram_text_cannot_raise_limits() {
        let o = Options::from_json(r#"{"limits": {"maxEdges": 1}}"#).unwrap();
        let src = "---\nconfig:\n  limits:\n    maxEdges: 10\n  maxEdges: 10\n---\n%%{init: {\"flowchart\": {\"curve\": \"linear\"}}}%%\nflowchart LR\n  A --> B --> C";
        assert_eq!(
            error_codes(render_with_warnings(src, &o)),
            ["CONFIG_SECURE_KEY", "CONFIG_SECURE_KEY", "EDGE_LIMIT"]
        );
        // Limits survive the merge with the source's config, `null` (no limit) included.
        let o = Options::from_json(r#"{"limits": {"maxEdges": null}, "maxEdges": 1}"#).unwrap();
        assert!(render(src, &o).is_ok());
    }

    #[cfg(all(feature = "flowchart", feature = "raster"))]
    #[test]
    fn the_output_limit_applies_to_every_output() {
        let src = "flowchart LR\n  A --> B";
        let o = Options::from_json(r#"{"limits": {"maxOutputLength": 100}}"#).unwrap();
        assert_eq!(error_codes(render_with_warnings(src, &o)), ["OUTPUT_LIMIT"]);
        assert_eq!(
            error_codes(render_image(src, &o, ImageFormat::Png)),
            ["OUTPUT_LIMIT"]
        );
        let o = Options::from_json(r#"{"limits": {"maxOutputLength": 5}}"#).unwrap();
        assert_eq!(
            error_codes(render_ascii_with_warnings(src, &o)),
            ["OUTPUT_LIMIT"]
        );
    }

    #[cfg(feature = "flowchart")]
    #[test]
    fn icon_packs() {
        const GLYPH: &str = "M0 0h16v16H0z";
        let packs = r#"[{"name": "fa", "icons": {"icons": {"car": {"body": "<path d=\"M0 0h16v16H0z\"/>"}}}}]"#;
        let src = "flowchart LR\n  a[\"fa:fa-car Car\"]";
        let render = |options: &str, src: &str| {
            let o = Options::from_json(options).unwrap();
            assert!(o.unknown_keys().is_empty(), "{options}");
            render_with_warnings(src, &o).unwrap()
        };
        assert!(!render("{}", src).svg.contains(GLYPH));
        let r = render(&format!(r#"{{"iconPacks": {packs}}}"#), src);
        assert!(r.svg.contains(GLYPH));
        assert!(r.warnings.is_empty());
        // An empty list turns the extension on: the icon is not resolved, and says why.
        let r = render(r#"{"iconPacks": []}"#, src);
        assert_eq!(r.warnings[0].code, "ICON_NOT_RENDERED");
        assert!(
            r.warnings[0]
                .message
                .contains(r#"no pack "fa" is registered"#)
        );
        // A later pack of the same name replaces the earlier one.
        let two = format!(
            r#"{{"iconPacks": [{{"name": "fa", "icons": {{"icons": {{}}}}}}, {}]}}"#,
            &packs[1..packs.len() - 1]
        );
        assert!(render(&two, src).svg.contains(GLYPH));
        // Diagram text cannot set it.
        let fm = format!("---\nconfig:\n  iconPacks: {packs}\n---\n{src}");
        let r = render("{}", &fm);
        assert!(!r.svg.contains(GLYPH));
        assert!(!r.warnings.is_empty());
        // A pack must be `{ name, icons }`.
        for bad in [
            r#"[{"name": "fa"}]"#,
            r#"[{"name": "", "icons": {}}]"#,
            r#"[{"name": "fa", "loader": 1, "icons": {}}]"#,
            r#"{"fa": {}}"#,
        ] {
            assert!(
                Options::from_json(&format!(r#"{{"iconPacks": {bad}}}"#)).is_err(),
                "{bad}"
            );
        }
        // With the extension on, numbers the SVG allow-list refuses fail the render, as
        // upstream checks a postRender's output again.
        #[cfg(feature = "sankey")]
        {
            let sankey = "sankey\nA,B,1\n";
            let huge = r#"{"sankey": {"width": 1e308}}"#;
            let svg = render_with_warnings(sankey, &Options::from_json(huge).unwrap())
                .unwrap()
                .svg;
            assert!(svg.contains("Infinity"));
            let on = r#"{"iconPacks": [], "sankey": {"width": 1e308}}"#;
            match render_with_warnings(sankey, &Options::from_json(on).unwrap()) {
                Err(Error::Internal { message }) => assert!(message.contains("allow-list")),
                other => panic!("{other:?}"),
            }
        }
    }

    #[cfg(feature = "flowchart")]
    #[test]
    fn security_options() {
        let src = "flowchart LR\n  A --> B\n  click A \"ftp://x.example/a\"\n  click B \"https://x.example/b\"";
        let codes = |json: &str| -> Vec<String> {
            let o = Options::from_json(json).unwrap();
            assert!(o.unknown_keys().is_empty(), "{json}");
            render_with_warnings(src, &o)
                .unwrap()
                .warnings
                .into_iter()
                .map(|d| d.code)
                .collect()
        };
        assert_eq!(codes("{}"), ["URL_REFUSED"]);
        // `null` is unset, as upstream's config merge drops it.
        assert_eq!(
            codes(r#"{"securityLevel": null, "linkSchemes": null}"#),
            ["URL_REFUSED"]
        );
        assert_eq!(
            codes(r#"{"securityLevel": "stricter"}"#),
            ["URL_REFUSED", "URL_REFUSED"]
        );
        assert_eq!(
            codes(r#"{"securityLevel": {"a": 1}}"#),
            ["SECURITY_LEVEL", "URL_REFUSED"]
        );
        assert_eq!(
            codes(r#"{"linkSchemes": ["ftp", "https"]}"#),
            Vec::<String>::new()
        );
        // Diagram text cannot set them.
        let o = Options::from_json(r#"{"linkSchemes": ["ftp"]}"#).unwrap();
        let fm = format!("---\nconfig:\n  securityLevel: stricter\n  linkSchemes: []\n---\n{src}");
        let warnings: Vec<String> = render_with_warnings(&fm, &o)
            .unwrap()
            .warnings
            .into_iter()
            .map(|d| d.code)
            .collect();
        assert_eq!(
            warnings,
            ["CONFIG_SECURE_KEY", "CONFIG_SECURE_KEY", "URL_REFUSED"]
        );
        // `linkSchemes` is a list of strings.
        for bad in [r#"{"linkSchemes": "ftp"}"#, r#"{"linkSchemes": [1]}"#] {
            assert!(Options::from_json(bad).is_err(), "{bad}");
        }
        let o =
            Options::from_json(r#"{"securityLevel": "stricter", "linkSchemes": ["ftp"]}"#).unwrap();
        let json = serde_json::to_value(&o).unwrap();
        assert_eq!(Options::from_json_value(json).unwrap(), o);
    }

    #[cfg(feature = "pie")]
    #[test]
    fn output_css_variables() {
        let src = "pie\n\"a\": 1";
        let svg = |json: &str| {
            let o = Options::from_json(json).unwrap();
            assert!(o.unknown_keys().is_empty(), "{json}");
            render(src, &o).unwrap()
        };
        let on = svg("{}");
        assert!(on.contains("var(--_"));
        // Only `false` turns them off, as upstream reads `cssVariables !== false`.
        for json in [
            r#"{"output": null}"#,
            r#"{"output": {"cssVariables": null}}"#,
            r#"{"output": {"cssVariables": true}}"#,
            r#"{"output": {"cssVariables": "false"}}"#,
        ] {
            assert_eq!(svg(json), on, "{json}");
        }
        let off = svg(r#"{"output": {"cssVariables": false}}"#);
        assert!(!off.contains("var("), "{off}");
        // Diagram text cannot set it, and config in the source keeps the option.
        let o = Options::from_json(r#"{"output": {"cssVariables": false}}"#).unwrap();
        let fm = format!("---\nconfig:\n  output:\n    cssVariables: true\n---\n{src}");
        let r = render_with_warnings(&fm, &o).unwrap();
        assert!(!r.svg.contains("var("));
        assert_eq!(r.warnings[0].code, "CONFIG_SECURE_KEY");
        let json = serde_json::to_value(&o).unwrap();
        assert_eq!(Options::from_json_value(json).unwrap(), o);
    }
}
