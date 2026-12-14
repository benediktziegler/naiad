// Ported from @mermaid-js/diagram-zenuml 13.0.0-beta.1, `src/layout/metrics.ts` (the `px` table;
// the `cell` table is ASCII output, which ZenUML does not have).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The layout's measures in px and the ones the config and the theme set.

use naiad_core::jsnum;
use naiad_core::layout::units::{PX_PROFILE, from_px};
use naiad_core::theme::Theme;

use crate::config::ZenumlConfig;

/// Config actor margins above this are not taken (`MAX_CONFIG`).
const MAX_CONFIG: f64 = 1e4;

/// The px measures of the layout and the render.
#[derive(Debug, Clone, PartialEq)]
pub struct Metrics {
    pub actor_margin: f64,
    pub mirror_actors: bool,
    pub show_sequence_numbers: bool,
    pub actor_radius: f64,
    pub glyph_band: f64,
    pub participant_min_width: f64,
    pub participant_min_height: f64,
    pub participant_pad_x: f64,
    pub participant_pad_y: f64,
    pub participant_line_gap: f64,
    pub starter_width: f64,
    pub starter_radius: f64,
    pub glyph_classic_height: f64,
    pub glyph_label_gap: f64,
    pub group_pad_x: f64,
    pub group_pad_top: f64,
    pub group_pad_bottom: f64,
    pub group_label_gap: f64,
    pub first_row_gap: f64,
    pub message_row_gap: f64,
    pub message_label_gap: f64,
    pub message_label_pad_x: f64,
    pub self_loop_reach: f64,
    pub self_loop_drop: f64,
    pub self_loop_after_gap: f64,
    pub activation_width: f64,
    pub activation_step_x: f64,
    pub activation_min_height: f64,
    pub activation_pad_bottom: f64,
    pub comment_pad_x: f64,
    pub comment_pad_y: f64,
    pub comment_gap_y: f64,
    pub comment_max_width: f64,
    pub fragment_pad_x: f64,
    pub fragment_pad_top: f64,
    pub fragment_pad_bottom: f64,
    pub fragment_nest_step_x: f64,
    pub fragment_tab_pad_x: f64,
    pub fragment_tab_height: f64,
    pub fragment_guard_gap_x: f64,
    pub fragment_section_gap_y: f64,
    pub fragment_section_header_h: f64,
    pub fragment_after_gap: f64,
    pub ref_height: f64,
    pub ref_pad_x: f64,
    pub ref_gap_y: f64,
    pub divider_pad_x: f64,
    pub divider_pad_y: f64,
    pub divider_gap_y: f64,
    pub title_gap_y: f64,
    pub diagram_margin_x: f64,
    pub diagram_margin_y: f64,
    pub footer_gap_y: f64,
    pub number_radius: f64,
    pub number_offset_x: f64,
    pub arrow_gap: f64,
    pub empty_width: f64,
    pub empty_height: f64,
}

/// A config or theme length: a finite number above 0, at most `MAX_CONFIG`; else 0.
fn theme_length(theme: &Theme, name: &str) -> f64 {
    let v = theme.number(name);
    if v.is_finite() && v > 0.0 {
        v.min(MAX_CONFIG)
    } else {
        0.0
    }
}

/// Upstream's `configNumber(value, 0, MAX_CONFIG, true)`: a number, or a string `Number` reads
/// (a blank one is 0), finite and at least 0, capped; else `None`.
fn config_margin(value: Option<&serde_json::Value>) -> Option<f64> {
    let n = match value? {
        serde_json::Value::Number(n) => n.as_f64()?,
        serde_json::Value::String(s) => jsnum::parse_number(s),
        _ => return None,
    };
    (n.is_finite() && n >= 0.0).then(|| n.min(MAX_CONFIG))
}

impl Metrics {
    /// The metrics for `config` and `theme` (`zenumlMetrics` in px).
    pub fn new(config: &ZenumlConfig, theme: &Theme) -> Metrics {
        let margin_px = config_margin(config.actor_margin.as_ref());
        let actor_margin = match margin_px {
            None => 50.0,
            Some(px) => from_px(&PX_PROFILE, px, true, 16.0),
        };
        Metrics {
            actor_margin,
            mirror_actors: config.mirror_actors(),
            show_sequence_numbers: config.show_sequence_numbers(),
            actor_radius: theme_length(theme, "zenumlActorRadius"),
            glyph_band: theme_length(theme, "zenumlGlyphBand"),
            participant_min_width: 110.0,
            participant_min_height: 44.0,
            participant_pad_x: 18.0,
            participant_pad_y: 10.0,
            participant_line_gap: 4.0,
            starter_width: 40.0,
            starter_radius: 10.0,
            glyph_classic_height: 42.0,
            glyph_label_gap: 6.0,
            group_pad_x: 16.0,
            group_pad_top: 12.0,
            group_pad_bottom: 16.0,
            group_label_gap: 8.0,
            first_row_gap: 30.0,
            message_row_gap: 26.0,
            message_label_gap: 8.0,
            message_label_pad_x: 20.0,
            self_loop_reach: 44.0,
            self_loop_drop: 24.0,
            self_loop_after_gap: 14.0,
            activation_width: 12.0,
            activation_step_x: 5.0,
            activation_min_height: 24.0,
            activation_pad_bottom: 12.0,
            comment_pad_x: 12.0,
            comment_pad_y: 8.0,
            comment_gap_y: 14.0,
            comment_max_width: 260.0,
            fragment_pad_x: 18.0,
            fragment_pad_top: 10.0,
            fragment_pad_bottom: 14.0,
            fragment_nest_step_x: 12.0,
            fragment_tab_pad_x: 10.0,
            fragment_tab_height: 22.0,
            fragment_guard_gap_x: 10.0,
            fragment_section_gap_y: 12.0,
            fragment_section_header_h: 22.0,
            fragment_after_gap: 14.0,
            ref_height: 54.0,
            ref_pad_x: 16.0,
            ref_gap_y: 16.0,
            divider_pad_x: 14.0,
            divider_pad_y: 6.0,
            divider_gap_y: 18.0,
            title_gap_y: 18.0,
            diagram_margin_x: 36.0,
            diagram_margin_y: 24.0,
            footer_gap_y: 28.0,
            number_radius: 9.0,
            number_offset_x: 14.0,
            arrow_gap: 2.0,
            empty_width: 200.0,
            empty_height: 80.0,
        }
    }
}
