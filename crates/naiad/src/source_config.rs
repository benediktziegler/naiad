// Ported from mermaid 13.0.0-alpha.2, `dist/api.js` (`analyse`, `contextFor`: the config a
// render resolves and the layout it asks for) and `dist/config-snapshot.js` (`SiteConfigs`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The config in a diagram's source, its front matter's `config` and its `%%{init}%%`
//! directives, merged over the render options as Mermaid merges it over `initialize()`.

use crate::{Diagnostic, Options, Range};
use naiad_core::config::{Object, merge, resolve_appearance_in, resolve_text, text_config_in};
use naiad_core::preprocess::Preprocessed;
use naiad_core::theme::ThemeConfig;
use serde_json::Value;

/// A diagram's own default layout engine and the names that alias it.
type OwnEngine = Option<(&'static str, &'static [&'static str])>;

/// The diagrams laid out by a graph layout engine, which read `layout`, each with its own
/// default engine (the layered one when `None`) and the names that alias it.
const GRAPH_DIAGRAMS: [(&str, OwnEngine); 11] = [
    ("flowchart", None),
    // A flowchart: its plugin has no engine of its own; the type asks for `swimlane` below.
    ("swimlane", None),
    ("class", None),
    ("state", None),
    ("er", None),
    ("requirement", None),
    ("usecase", None),
    ("agentflow", None),
    ("json", None),
    ("mindmap", Some(("tree", &["cose-bilkent"]))),
    ("architecture", Some(("compass", &[]))),
];

/// The diagrams that draw with naiad's own `pinned` layout: their nodes take `@{ x, y }`.
/// Swimlanes would lose their lanes.
const PINNED_DIAGRAMS: [&str; 2] = ["flowchart", "agentflow"];

/// Whether the front matter asks for naiad's own `pinned` layout for the diagram `id`
/// (`naiad: { layout: pinned }`), or the warning for a `naiad` block that asks for something
/// else. It is not a value of `config.layout`: Mermaid reads that key, and an unknown name there
/// changes what it draws.
fn asks_for_pins(pre: &Preprocessed, id: &str) -> Result<bool, Diagnostic> {
    use naiad_core::yaml::{YamlValue, get};
    let Some(front) = &pre.front_matter else {
        return Ok(false);
    };
    let warning = |code, message: String| Err(Diagnostic::warning(code, message, front.range));
    let layout = match &front.naiad {
        None | Some(YamlValue::Null) => return Ok(false),
        Some(YamlValue::Map(own)) => get(own, "layout"),
        Some(_) => {
            return warning(
                "NAIAD_BLOCK",
                "The front matter `naiad` should be a mapping such as `layout: pinned`; it was ignored.".into(),
            );
        }
    };
    match layout {
        None | Some(YamlValue::Null) => Ok(false),
        Some(YamlValue::String(name)) if name == "pinned" => {
            if PINNED_DIAGRAMS.contains(&id) {
                return Ok(true);
            }
            warning(
                "NAIAD_LAYOUT",
                format!(
                    "The pinned layout draws flowcharts and agentflows, not {id} diagrams; it was ignored."
                ),
            )
        }
        Some(_) => warning(
            "NAIAD_LAYOUT",
            "The front matter `naiad.layout` can only be `pinned`; it was ignored.".into(),
        ),
    }
}

/// What [`resolve`] found.
pub(crate) struct Resolved {
    /// The options with the source's config merged in, or `None` when the source has none.
    /// Boxed: `Options` is some 20 KB, copied each time a `Resolved` moves otherwise.
    pub options: Option<Box<Options>>,
    /// A section's `theme` that beats the options' own, when the source has no config.
    theme: Option<String>,
    /// A `markdownAlwaysOn` that beats the options' own (a section's, or the plugin's default),
    /// when the source has no config.
    markdown: Option<bool>,
    /// Warnings about the source's config, which upstream reports after the preprocessor's.
    pub warnings: Vec<Diagnostic>,
    /// Warnings about the layout, which upstream reports just before the theme's.
    pub layout_warnings: Vec<Diagnostic>,
    /// The layout asked for, else the diagram's own default (`tree` for mindmaps, else
    /// `layered`).
    pub layout: String,
    /// Whether the source asks for naiad's own `pinned` layout, in place of `layout`.
    pub pinned: bool,
    /// Whether the diagram is laid out by a graph layout engine (reads `layout`).
    pub graph: bool,
}

impl Resolved {
    /// `theme`, the options' own theme config, with the section's `theme` and
    /// `markdownAlwaysOn` in the place of the root's.
    pub fn apply_appearance(&self, theme: &mut ThemeConfig) {
        if let Some(name) = &self.theme {
            theme.theme = Some(name.clone());
        }
        if let Some(on) = self.markdown {
            theme.markdown_always_on = on;
        }
    }
}

/// The diagram sections whose plugin defaults set `markdownAlwaysOn: true` (13.0.0).
const MARKDOWN_ON: [&str; 6] = [
    "er",
    "state",
    "kanban",
    "mindmap",
    "requirement",
    "architecture",
];

/// Merges the config in `pre` over `options` for a diagram of type `id` (its config section);
/// `elk` when the source starts with `flowchart-elk`, which asks for the `elk` layout below
/// the author's config.
pub(crate) fn resolve(pre: &Preprocessed, id: &str, elk: bool, options: &Options) -> Resolved {
    let id = config_section(id);
    // A type may read its own section on top of its plugin's (`swimlane` over `flowchart`,
    // D534): both, highest first.
    let sections: &[&str] = if id == "swimlane" {
        &["swimlane", "flowchart"]
    } else {
        std::slice::from_ref(&id)
    };
    let sources = text_config_in(pre, sections);
    let mut warnings = Vec::new();
    let text = resolve_text(&sources, &mut warnings);
    // Without config in the source only the theme and layout are read from the site layer:
    // the root `theme` and `layout`, and a section's `theme` (read for `venn`, `gantt`,
    // `wardley-beta`, `usecase` and `agentflow`, whose `theme` beats the root's) and `layout`
    // (`usecase`, `agentflow`),
    // so the options are not serialized: that would be most of a small render's time.
    let scoped = section_theme(options, id);
    let mut site = if sources.is_empty() && sections.len() == 1 {
        let mut site = Object::new();
        for (key, value) in [
            ("theme", &options.theme),
            ("layout", &options.layout),
            ("markdownAlwaysOn", &options.markdown_always_on),
        ] {
            if let Some(value) = value {
                site.insert(key.into(), value.clone());
            }
        }
        let layout = section_layout(options, id);
        if scoped.is_some() || layout.is_some() {
            let mut section = Object::new();
            for (key, value) in [("theme", scoped), ("layout", layout)] {
                if let Some(value) = value {
                    section.insert(key.into(), value.clone());
                }
            }
            site.insert(id.into(), Value::Object(section));
        }
        site
    } else {
        match serde_json::to_value(options) {
            Ok(Value::Object(site)) => site,
            _ => Object::new(),
        }
    };
    // A section's `markdownAlwaysOn` (kept aside by `Options`) joins its section.
    for (section, value) in &options.section_markdown {
        let mut object = match site.get(section) {
            Some(Value::Object(o)) => o.clone(),
            _ => Object::new(),
        };
        object.insert("markdownAlwaysOn".into(), value.clone());
        site.insert(section.clone(), Value::Object(object));
    }
    // Mermaid's snapshot of `initialize()`: a root `fontFamily` also sets
    // `themeVariables.fontFamily` when that is not there, before diagram text merges in.
    if let Some(Value::String(family)) = site.get("fontFamily").cloned() {
        match site.get_mut("themeVariables") {
            Some(Value::Object(vars)) => {
                if !vars.contains_key("fontFamily") {
                    vars.insert("fontFamily".into(), Value::String(family));
                }
            }
            _ => {
                let mut vars = Object::new();
                vars.insert("fontFamily".into(), Value::String(family));
                site.insert("themeVariables".into(), Value::Object(vars));
            }
        }
    }
    let own = GRAPH_DIAGRAMS
        .iter()
        .find(|(d, _)| *d == id)
        .map(|(_, own)| *own);
    let mut plugin = Object::new();
    // The diagrams whose plugin defaults read every label as Markdown (13.0.0, each package's
    // `generated/config-defaults.js`), below the author's config.
    if MARKDOWN_ON.contains(&id) {
        let mut section = Object::new();
        section.insert("markdownAlwaysOn".into(), Value::Bool(true));
        plugin.insert(id.into(), Value::Object(section));
    }
    // The plugin's engine sits below the author's config.
    if let Some(Some((engine, _))) = own {
        plugin.insert("layout".into(), engine.into());
    }
    if elk {
        plugin.insert("layout".into(), "elk".into());
    }
    // The type's default layout (`swimlane-beta` asks for `swimlane`) sits below the author's
    // config too.
    if id == "swimlane" {
        plugin.insert("layout".into(), "swimlane".into());
    }
    let mut defaults = Object::new();
    defaults.insert("theme".into(), "default".into());
    defaults.insert("layout".into(), "layered".into());
    let layers = [&text, &site, &plugin, &defaults];

    let mut theme = None;
    let mut markdown = None;
    let options = if sources.is_empty() && sections.len() == 1 {
        // A section's `theme` and `markdownAlwaysOn` land on the top level: they are kept
        // beside the options, which are not cloned for them.
        theme = scoped.and_then(Value::as_str).map(str::to_owned);
        markdown = options
            .section_markdown
            .iter()
            .find(|(s, _)| s == id)
            .and_then(|(_, v)| v.as_bool())
            .or_else(|| {
                (MARKDOWN_ON.contains(&id)
                    && !options
                        .markdown_always_on
                        .as_ref()
                        .is_some_and(Value::is_boolean))
                .then_some(true)
            });
        None
    } else {
        let mut merged = site.clone();
        merge(&mut merged, &text);
        resolve_appearance_in(&mut merged, sections, &layers);
        // Config sections read any value in them, but a section that is not an object (say
        // `pie: 5`) is the defaults, as upstream reads `config.pie ?? {}`.
        for (key, value) in merged.iter_mut() {
            let mut one = Object::new();
            one.insert(key.clone(), value.clone());
            if !value.is_object() && Options::from_json_value(Value::Object(one)).is_err() {
                *value = Value::Object(Object::new());
            }
        }
        // That leaves only a broken serializer to fail; the options then stay as given.
        Options::from_json_value(Value::Object(merged.clone()))
            .ok()
            .map(|mut resolved| {
                resolved.id.clone_from(&options.id);
                resolved.set_unknown_keys(options.unknown_keys().to_vec());
                Box::new(resolved)
            })
    };
    let mut appearance = Object::new();
    resolve_appearance_in(&mut appearance, sections, &layers);
    let layout = appearance
        .get("layout")
        .and_then(Value::as_str)
        .unwrap_or("layered");
    let pinned = asks_for_pins(pre, id).unwrap_or_else(|warning| {
        warnings.push(warning);
        false
    });
    Resolved {
        options,
        theme,
        markdown,
        warnings,
        layout_warnings: match own {
            Some(_) if pinned => Vec::new(),
            Some(own) => layout_warning(layout, own)
                .into_iter()
                .chain(lanes_not_drawn(layout, id))
                .collect(),
            None => Vec::new(),
        },
        layout: layout.to_owned(),
        pinned,
        graph: own.is_some(),
    }
}

/// The config section of the diagram `id` (see [`crate::Diagram::config_section`]).
fn config_section(id: &str) -> &str {
    crate::DIAGRAMS
        .iter()
        .find(|d| d.id == id)
        .map_or(id, |d| d.config_section())
}

/// A section's `layout` in `options`, which beats the root's: read for `usecase` and
/// `agentflow`, the sections with their own `layout` key that naiad reads.
#[cfg_attr(
    not(any(feature = "usecase", feature = "agentflow")),
    allow(unused_variables)
)]
fn section_layout<'a>(options: &'a Options, id: &str) -> Option<&'a Value> {
    #[cfg(feature = "usecase")]
    if id == naiad_usecase::ID {
        return options.usecase.layout.as_ref().filter(|l| l.is_string());
    }
    #[cfg(feature = "agentflow")]
    if id == naiad_agentflow::ID {
        return options.agentflow.layout.as_ref().filter(|l| l.is_string());
    }
    None
}

/// The `theme` of `id`'s config section, when it is a string (v12's per-diagram theme, which
/// upstream's `resolveAppearance` puts above the root `theme` of the same layer).
#[cfg_attr(
    not(any(
        feature = "venn",
        feature = "gantt",
        feature = "wardley",
        feature = "usecase",
        feature = "agentflow"
    )),
    allow(unused_variables)
)]
fn section_theme<'a>(options: &'a Options, id: &str) -> Option<&'a Value> {
    #[cfg(feature = "venn")]
    if id == naiad_venn::ID {
        return options
            .venn
            .theme
            .as_ref()
            .filter(|theme| theme.is_string());
    }
    #[cfg(feature = "gantt")]
    if id == naiad_gantt::ID {
        return options
            .gantt
            .theme
            .as_ref()
            .filter(|theme| theme.is_string());
    }
    #[cfg(feature = "wardley")]
    if id == naiad_wardley::SECTION {
        return options
            .wardley
            .theme
            .as_ref()
            .filter(|theme| theme.is_string());
    }
    #[cfg(feature = "usecase")]
    if id == naiad_usecase::ID {
        return options
            .usecase
            .theme
            .as_ref()
            .filter(|theme| theme.is_string());
    }
    #[cfg(feature = "agentflow")]
    if id == naiad_agentflow::ID {
        return options
            .agentflow
            .theme
            .as_ref()
            .filter(|theme| theme.is_string());
    }
    None
}

/// D862 (#690): any graph type may select `swimlane` (D535), but only flowchart's lane part
/// reaches the drawing: any other type's groups are placed as plain groups, with one warning.
fn lanes_not_drawn(layout: &str, id: &str) -> Option<Diagnostic> {
    (layout == "swimlane" && !matches!(id, "flowchart" | "swimlane")).then(|| {
        Diagnostic::warning(
            "SWIMLANE_LANES_NOT_DRAWN",
            format!(
                "Layout \"swimlane\" draws lanes only for flowchart; this {id} diagram's groups are placed side by side as plain groups."
            ),
            Range::default(),
        )
    })
}

/// The warning for a layout naiad does not have: it lays out with the diagram's own engine
/// (`own`, with its aliases) or the built-in layered one.
fn layout_warning(name: &str, own: OwnEngine) -> Option<Diagnostic> {
    // Peers of `layered` that any graph diagram may pick. Upstream has `grid` in a package of
    // its own; naiad always has it.
    if matches!(name, "layered" | "dagre" | "compass" | "swimlane" | "grid") {
        return None;
    }
    let engine = match own {
        Some((engine, aliases)) => {
            if name == engine || aliases.contains(&name) {
                return None;
            }
            engine
        }
        None => "layered",
    };
    // D888: `tidy-tree` names its own package, as ELK does.
    let package = if name == "elk" || name.starts_with("elk.") {
        Some(("ELK_NOT_INSTALLED", "elk"))
    } else if name == "tidy-tree" {
        Some(("TIDY_TREE_NOT_INSTALLED", "tidy-tree"))
    } else {
        None
    };
    Some(if let Some((code, package)) = package {
        Diagnostic::warning(
            code,
            format!(
                "Layout \"{name}\" needs @mermaid-js/layout-{package}, which is not registered; using the built-in {engine} engine."
            ),
            Range::default(),
        )
    } else {
        Diagnostic::warning(
            "LAYOUT_UNKNOWN",
            format!("Unknown layout \"{name}\"; using the built-in {engine} engine."),
            Range::default(),
        )
    })
}
