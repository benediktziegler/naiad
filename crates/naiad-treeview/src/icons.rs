// Ported from @mermaid-js/diagram-treeview 13.0.0-alpha.1, `src/icons.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Which icon a node draws (v12's `detectIcon` and `getNodeIcon`): `pack:name`, or
//! `mermaid-treeview:file` / `mermaid-treeview:folder` for the two built-in glyphs, which
//! treeView draws itself. The icon maps are read by own key.

use serde_json::{Map, Value};

use crate::config::TreeViewOptions;

/// The prefix of the built-in glyphs.
pub const BUILTIN_ICON_PACK: &str = "mermaid-treeview";

/// Whether `name` (as [`resolve_icon`] gives it) is one of the built-in glyphs.
pub fn is_builtin_icon(name: &str) -> bool {
    name == "mermaid-treeview:file" || name == "mermaid-treeview:folder"
}

fn own<'a>(map: Option<&'a Map<String, Value>>, key: &str) -> Option<&'a str> {
    map?.get(key)?.as_str()
}

/// The icon the maps give a file name: an exact `filenameIcons` match, else its last extension
/// in `extensionIcons` (with the `.`, then without), case-insensitive; dotfiles have none.
fn detect_icon<'a>(name: &str, options: &'a TreeViewOptions) -> Option<&'a str> {
    if let Some(by_name) = own(options.filename_icons.as_ref(), name)
        && !by_name.is_empty()
    {
        return Some(by_name);
    }
    let dot = name.rfind('.')?;
    if dot == 0 {
        return None;
    }
    let ext = name[dot..].to_lowercase();
    own(options.extension_icons.as_ref(), &ext)
        .or_else(|| own(options.extension_icons.as_ref(), &ext[1..]))
}

/// An unprefixed name: a built-in glyph, else in `defaultIconPack`, else the built-in pack.
fn qualify(icon: &str, default_icon_pack: &str) -> String {
    if icon.contains(':') {
        return icon.to_owned();
    }
    if icon == "file" || icon == "folder" || default_icon_pack.is_empty() {
        return format!("{BUILTIN_ICON_PACK}:{icon}");
    }
    format!("{default_icon_pack}:{icon}")
}

/// The icon to draw for a node, or `None`: `icon(none)` (and `icon()`) draws none; any other
/// `icon(…)` wins; else with `showIcons` a file takes what the maps give (`none` hides it) and
/// otherwise the built-in `file` or `folder`.
pub fn resolve_icon(
    name: &str,
    directory: bool,
    icon: Option<&str>,
    options: &TreeViewOptions,
) -> Option<String> {
    match icon {
        Some("none") => return None,
        Some(i) if !i.is_empty() => return Some(qualify(i, &options.default_icon_pack)),
        _ => {}
    }
    if !options.show_icons {
        return None;
    }
    if !directory {
        match detect_icon(name, options) {
            Some("none") => return None,
            Some(d) if !d.is_empty() => return Some(qualify(d, &options.default_icon_pack)),
            _ => {}
        }
    }
    Some(format!(
        "{BUILTIN_ICON_PACK}:{}",
        if directory { "folder" } else { "file" }
    ))
}
