// Ported from @mermaid-js/shared 13.0.0-beta.3, `src/config/group-title-position.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Where a group's title sits: upstream's `groupTitlePositions`, the reader of
//! `groupTitlePosition` that flowchart, state, agentflow, class and er share.
//!
//! Shared by the diagrams that take group titles (flowchart, state, agentflow, class, er). Two
//! parts are not here yet: the root `groupTitlePosition` (core's `ThemeConfig` does not carry
//! it) and `auto`, which needs core's title ladder (`layout/title-ladder.ts`). `auto` reads as
//! no position.

use crate::yaml::YamlValue;
use crate::{Diagnostic, Range};
use serde_json::Value as Json;

/// Every position a group title can take.
const POSITIONS: [&str; 6] = [
    "top-left",
    "top-center",
    "top-right",
    "bottom-left",
    "bottom-center",
    "bottom-right",
];

/// How one diagram reads its group titles.
#[derive(Clone, Copy)]
pub struct Rule {
    /// The diagram's config section, and the prefix of the warning codes (`FLOWCHART`).
    pub ty: &'static str,
    /// Whether the diagram takes titles at the bottom (`top-*` only otherwise).
    pub bottom: bool,
    /// Whether a group's own `titlePosition` overrides the config (flowchart's subgraphs).
    pub own: bool,
}

impl Rule {
    /// The values the diagram takes, as the warnings list them.
    fn values(self) -> String {
        let mut all: Vec<&str> = if self.bottom {
            POSITIONS.to_vec()
        } else {
            POSITIONS[..3].to_vec()
        };
        all.push("auto");
        all.join(", ")
    }
}

/// What a value reads as: `Some(Some(position))`, `Some(None)` for `auto` (no position, see the
/// module note), or `None` when the value is not one the diagram takes.
fn place(rule: Rule, value: &str) -> Option<Option<&'static str>> {
    if value == "auto" {
        return Some(None);
    }
    let at = *POSITIONS.iter().find(|p| **p == value)?;
    (rule.bottom || at.starts_with("top")).then_some(Some(at))
}

/// The position each group title takes from the config: `groupTitlePosition` of the diagram's
/// section. Read once per layout; a value it does not take warns once.
pub struct GroupTitles {
    rule: Rule,
    fallback: Option<&'static str>,
}

impl GroupTitles {
    /// Reads the config's `groupTitlePosition` (`null` and unset are the same).
    pub fn new(config: Option<&Json>, rule: Rule, warnings: &mut Vec<Diagnostic>) -> Self {
        let fallback = match config {
            None => None,
            Some(value) => match value.as_str().and_then(|s| place(rule, s)) {
                Some(at) => at,
                None => {
                    let path = format!("{}.groupTitlePosition", rule.ty);
                    warnings.push(Diagnostic::warning(
                        &format!("{}_CONFIG_IGNORED", rule.ty.to_uppercase()),
                        format!(
                            "Ignored {path}: it is not one of {}; using the default",
                            rule.values()
                        ),
                        Range::default(),
                    ));
                    None
                }
            },
        };
        Self { rule, fallback }
    }

    /// The position of the group `id`: its own `titlePosition` (`own`, for a rule that reads
    /// one) when that is a position, else the config's. A value that is not one warns once.
    pub fn of(
        &self,
        own: Option<&YamlValue>,
        id: &str,
        warnings: &mut Vec<Diagnostic>,
    ) -> Option<&'static str> {
        let Some(own) = own.filter(|_| self.rule.own) else {
            return self.fallback;
        };
        if let YamlValue::String(s) = own
            && let Some(at) = place(self.rule, s)
        {
            return at;
        }
        let instead = self.fallback.unwrap_or("the default");
        warnings.push(Diagnostic::warning(
            &format!("{}_TITLE_POSITION", self.rule.ty.to_uppercase()),
            format!(
                "Ignored titlePosition of subgraph \"{id}\": it is not one of {}; using {instead}",
                self.rule.values()
            ),
            Range::default(),
        ));
        self.fallback
    }
}
