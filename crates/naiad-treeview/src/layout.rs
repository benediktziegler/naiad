// Ported from mermaid 12.3.0, `src/diagrams/treeView/renderer.ts` (`positionLabel`,
// `positionLine`, `drawTree`) and `icons.ts` (`detectIcon`, `qualifyIcon`, `getNodeIcon`).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The geometry of a tree view: one row per node, the lines that join them, and the size.

use naiad_core::text::{Font, Measurer, Style};

use crate::config::TreeViewConfig;
use crate::model::{Node, TreeViewModel};

/// The size of an icon.
pub const ICON_SIZE: f64 = 14.0;
/// The space between an icon and its label.
pub const ICON_GAP: f64 = 4.0;
/// The space between the longest label and the descriptions.
pub const DESC_GAP: f64 = 16.0;
/// The labels' font size, as v12's styles set it (`labelFontSize`).
pub const FONT_SIZE: f64 = 16.0;
/// The prefix of the built-in icons (`folder` and `file`).
pub const ICON_PREFIX: &str = "mermaid-treeview";

/// A row: a node's label, with its icon, description and highlight.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The node, an index into [`TreeViewModel::nodes`].
    pub node: usize,
    /// The label's class (`treeView-node-label`, `treeView-node-dir`, the node's class).
    pub class: String,
    /// The label's left end.
    pub x: f64,
    /// The label's middle.
    pub y: f64,
    /// The icon's name (with its pack) and its top left corner.
    pub icon: Option<(String, f64, f64)>,
    /// The description's left end, when the node has one (its `y` is the label's).
    pub description_x: Option<f64>,
    /// The highlight's `x`, `y`, `width` and `height` (its corners are rounded by 3).
    pub highlight: Option<[f64; 4]>,
}

/// A line of the tree.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Line {
    /// Start `x`.
    pub x1: f64,
    /// Start `y`.
    pub y1: f64,
    /// End `x`.
    pub x2: f64,
    /// End `y`.
    pub y2: f64,
}

/// A laid out tree view.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeViewLayout {
    /// The rows, depth first.
    pub rows: Vec<Row>,
    /// The lines, in the order v12 draws them.
    pub lines: Vec<Line>,
    /// `totalWidth`.
    pub width: f64,
    /// `totalHeight`.
    pub height: f64,
}

/// `detectIcon`: the icon `filenameIcons` or `extensionIcons` give a file.
fn detect_icon<'a>(name: &str, config: &'a TreeViewConfig) -> Option<&'a str> {
    if let Some(icon) = config.filename_icons.get(name).filter(|i| !i.is_empty()) {
        return Some(icon);
    }
    let dot = name.rfind('.')?;
    if dot == 0 {
        return None;
    }
    let ext = name[dot..].to_lowercase();
    config
        .extension_icons
        .get(&ext)
        .or_else(|| config.extension_icons.get(&ext[1..]))
        .map(String::as_str)
}

/// `qualifyIcon`: an icon name with its pack.
fn qualify_icon(icon: &str, default_pack: &str) -> String {
    if icon.contains(':') {
        icon.to_owned()
    } else if icon == "folder" || icon == "file" || default_pack.is_empty() {
        format!("{ICON_PREFIX}:{icon}")
    } else {
        format!("{default_pack}:{icon}")
    }
}

/// `getNodeIcon`: the icon a node shows, if any.
pub fn node_icon(node: &Node, config: &TreeViewConfig) -> Option<String> {
    match node.icon.as_deref() {
        Some("none") => return None,
        Some(icon) if !icon.is_empty() => {
            return Some(qualify_icon(icon, &config.default_icon_pack));
        }
        _ => {}
    }
    if !config.show_icons {
        return None;
    }
    if !node.directory {
        match detect_icon(&node.name, config) {
            Some("none") => return None,
            // v12 drops an empty icon here (`if (detected)`).
            Some(d) if !d.is_empty() => {
                return Some(qualify_icon(d, &config.default_icon_pack));
            }
            _ => {}
        }
    }
    Some(format!(
        "{ICON_PREFIX}:{}",
        if node.directory { "folder" } else { "file" }
    ))
}

/// Whether a class list holds `highlight`.
fn highlighted(class: Option<&str>) -> bool {
    class.is_some_and(|c| c.split_whitespace().any(|c| c == "highlight"))
}

/// What `drawTree` accumulates.
struct State {
    rows: Vec<Row>,
    lines: Vec<Line>,
    label_right: Vec<f64>,
    /// Each node's `BBox`: `x`, `y` and `height`.
    bbox: Vec<[f64; 3]>,
    width: f64,
    height: f64,
}

impl State {
    /// `drawNode` (with `positionLabel` and the node's horizontal line).
    fn visit(
        &mut self,
        model: &TreeViewModel,
        config: &TreeViewConfig,
        width_of: &dyn Fn(&str) -> f64,
        i: usize,
        depth: usize,
    ) {
        let node = &model.nodes[i];
        let indent = depth as f64 * (config.row_indent + config.padding_x);
        let y = self.height;
        let mut class = String::from("treeView-node-label");
        if node.directory {
            class.push_str(" treeView-node-dir");
        }
        if let Some(c) = &node.css_class {
            class.push(' ');
            class.push_str(c);
        }
        let icon = node_icon(node, config);
        let shift = if icon.is_some() {
            ICON_SIZE + ICON_GAP
        } else {
            0.0
        };
        let label_width = width_of(&node.name);
        let height = FONT_SIZE + config.padding_y * 2.0;
        let label_x = indent + config.padding_x + shift;
        self.label_right.push(label_x + label_width);
        let width = label_width + config.padding_x * 2.0 + shift;
        self.bbox[i] = [indent, y, height];
        self.rows.push(Row {
            node: i,
            class,
            x: label_x,
            y: y + height / 2.0,
            icon: icon.map(|n| (n, indent + config.padding_x, y + config.padding_y)),
            description_x: None,
            highlight: highlighted(node.css_class.as_deref()).then_some([
                indent,
                y + 1.0,
                0.0,
                height - 2.0,
            ]),
        });
        self.lines.push(Line {
            x1: indent - config.row_indent,
            y1: y + height / 2.0,
            x2: indent,
            y2: y + height / 2.0,
        });
        self.width = self.width.max(indent + width);
        self.height += height;
    }
}

/// What v12's `drawTree` computes, with labels measured at [`FONT_SIZE`] in `family` (v12's
/// `getBBox`; as in the jsdom v12 is compared in, every label is measured at weight 400 and is
/// [`FONT_SIZE`] high).
pub fn layout_tree(
    model: &TreeViewModel,
    config: &TreeViewConfig,
    measurer: &dyn Measurer,
    family: &str,
) -> TreeViewLayout {
    let font = Font {
        family: family.to_owned(),
        size: FONT_SIZE,
        weight: 400,
    };
    let width_of = |t: &str| measurer.width(t, &font, Style::NONE);
    let mut st = State {
        rows: Vec::with_capacity(model.nodes.len()),
        lines: Vec::new(),
        label_right: Vec::with_capacity(model.nodes.len()),
        bbox: vec![[0.0; 3]; model.nodes.len()],
        width: 0.0,
        height: 0.0,
    };
    // `processNode`, iteratively: (node, depth, next child to visit).
    st.visit(model, config, &width_of, 0, 0);
    let mut stack: Vec<(usize, usize, usize)> = vec![(0, 0, 0)];
    while let Some(top) = stack.last_mut() {
        let (i, depth, next) = *top;
        let node = &model.nodes[i];
        if let Some(&child) = node.children.get(next) {
            top.2 += 1;
            st.visit(model, config, &width_of, child, depth + 1);
            stack.push((child, depth + 1, 0));
            continue;
        }
        stack.pop();
        if let Some(&last) = node.children.last() {
            let [x, y, height] = st.bbox[i];
            let [_, end_y, end_height] = st.bbox[last];
            st.lines.push(Line {
                x1: x + config.padding_x,
                y1: y + height,
                x2: x + config.padding_x,
                y2: end_y + end_height / 2.0 + config.line_thickness / 2.0,
            });
        }
    }
    let State {
        mut rows,
        lines,
        label_right,
        width: mut total_width,
        height: total_height,
        ..
    } = st;

    if rows.iter().any(|r| {
        model.nodes[r.node]
            .description
            .as_deref()
            .is_some_and(|d| !d.is_empty())
    }) {
        let max_right = label_right
            .iter()
            .copied()
            .fold(f64::NEG_INFINITY, f64::max);
        let desc_x = max_right + DESC_GAP;
        for row in &mut rows {
            if let Some(d) = model.nodes[row.node]
                .description
                .as_deref()
                .filter(|d| !d.is_empty())
            {
                row.description_x = Some(desc_x);
                total_width = total_width.max(desc_x + width_of(d) + config.padding_x);
            }
        }
    }
    for row in &mut rows {
        if let Some(h) = &mut row.highlight {
            let w = total_width - h[0] + 8.0;
            h[2] = w;
            total_width = total_width.max(h[0] + w + 2.0);
        }
    }
    TreeViewLayout {
        rows,
        lines,
        width: total_width,
        height: total_height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, directory: bool, icon: Option<&str>) -> Node {
        Node {
            level: 0,
            name: name.into(),
            directory,
            css_class: None,
            icon: icon.map(Into::into),
            description: None,
            depth: 1,
            children: Vec::new(),
        }
    }

    #[test]
    fn picks_icons_as_v12() {
        let mut c = TreeViewConfig::default();
        assert_eq!(node_icon(&node("a.rs", false, None), &c), None);
        assert_eq!(
            node_icon(&node("a.rs", false, Some("rust")), &c).as_deref(),
            Some("mermaid-treeview:rust")
        );
        c.show_icons = true;
        c.default_icon_pack = "logos".into();
        c.extension_icons.insert("rs".into(), "rust".into());
        c.extension_icons.insert(".md".into(), "none".into());
        assert_eq!(
            node_icon(&node("A.RS", false, None), &c).as_deref(),
            Some("logos:rust")
        );
        assert_eq!(node_icon(&node("x.md", false, None), &c), None);
        assert_eq!(
            node_icon(&node(".rs", false, None), &c).as_deref(),
            Some("mermaid-treeview:file")
        );
        assert_eq!(
            node_icon(&node("src", true, Some("folder")), &c).as_deref(),
            Some("mermaid-treeview:folder")
        );
        assert_eq!(node_icon(&node("src", true, Some("none")), &c), None);
    }
}
