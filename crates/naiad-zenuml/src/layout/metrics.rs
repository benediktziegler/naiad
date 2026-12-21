// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/layout/metrics.ts` (the `px` table;
// the `cell` table is ASCII output, which naiad does not have for ZenUML).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The layout's measures in px and the ones the config and the theme set.

use naiad_core::jsnum;
use naiad_core::layout::units::{PX_PROFILE, from_px};
use naiad_core::theme::Theme;

use crate::config::ZenumlConfig;

pub(crate) const FRAGMENT_TAB_HEIGHT: f64 = 25.0;
pub(crate) const FRAME_TAB_CUT: f64 = 10.0;
pub(crate) const REF_BODY_PADDING: f64 = 8.0;
pub(crate) const COMMENT_CODE_PADDING: f64 = 2.0;
pub(crate) const COMMENT_LINE_HEIGHT: f64 = 20.0;
pub(crate) const COMMENT_FONT_ASCENT: f64 = 15.0;
pub(crate) const LIFELINE_STROKE: f64 = 1.0;
pub(crate) const FRAME_STROKE: f64 = 1.0;
pub(crate) const PARTICIPANT_BOX_PADDING: f64 = 16.0;
pub(crate) const PARTICIPANT_ICON_ROW_WIDTH: f64 = 28.0;
pub(crate) const PARTICIPANT_EMOJI_WIDTH: f64 = 22.0;
pub(crate) const STEREOTYPE_BOX_OVERHEAD: f64 = 8.0;
pub(crate) const MIN_PARTICIPANT_WIDTH: f64 = 80.0;
pub(crate) const PARTICIPANT_MAX_WIDTH: f64 = 250.0;
pub(crate) const RETURN_STROKE_OFFSET: f64 = 1.0;
pub(crate) const FRAGMENT_PADDING: f64 = 10.0;
pub(crate) const LABEL_PADDING: f64 = 10.0;
pub(crate) const CORE_STATEMENT_MARGIN: f64 = 16.0;
pub(crate) const CORE_FRAGMENT_GUARD: f64 = 28.0;
pub(crate) const FRAGMENT_PAD_BOTTOM: f64 = 10.0;
pub(crate) const CORE_FRAGMENT_HEADER: f64 = FRAGMENT_TAB_HEIGHT + FRAME_STROKE;
pub(crate) const CORE_FRAGMENT_SECTION_SEPARATOR: f64 = 9.0;
pub(crate) const CORE_TRY_SECTION_LABEL: f64 = 20.0;
pub(crate) const MESSAGE_STROKE: f64 = 1.0;
pub(crate) const HEAD_LENGTH: f64 = 5.15;
pub(crate) const HEAD_HALF_WIDTH: f64 = 3.25;
pub(crate) const DIVIDER_PADDING_X: f64 = 8.0;
pub(crate) const DIVIDER_BOX_HEIGHT: f64 = 28.0;
pub(crate) const GROUP_BORDER_HALF: f64 = 0.5;
/// Config actor margins above this are not taken (`MAX_CONFIG`).
const MAX_CONFIG: f64 = 1e4;
/// Header and inset measured from the Core frame and participant border boxes.
pub(crate) const CORE_FRAME_HEADER: f64 = 34.0;
pub(crate) const CORE_PARTICIPANT_INSET_TOP: f64 = 28.0;
/// ZenUML Core ref border, padding, margins and 20px text line.
pub(crate) const CORE_REF_HEIGHT: f64 = 74.0;

/// Core HTML self-call offsets from the message row top, in CSS pixels.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SelfCall {
    pub height: f64,
    pub label_baseline: f64,
    pub arrow_top: f64,
}

/// The activation starts at row top + 29px. Its top stroke is inset 0.5px.
pub(crate) const CORE_SELF_CALL_SYNC: SelfCall = SelfCall {
    height: 31.0,
    label_baseline: 13.0,
    arrow_top: 15.0,
};
pub(crate) const CORE_SELF_CALL_ASYNC: SelfCall = SelfCall {
    height: 44.0,
    label_baseline: 15.0,
    arrow_top: 20.0,
};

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
    pub group_pad_x: f64,
    pub group_pad_top: f64,
    pub group_pad_bottom: f64,
    pub group_label_gap: f64,
    pub first_row_gap: f64,
    pub message_row_gap: f64,
    pub message_label_pad_x: f64,
    pub self_loop_reach: f64,
    pub self_loop_after_gap: f64,
    pub activation_width: f64,
    pub activation_step_x: f64,
    pub activation_min_height: f64,
    pub activation_pad_bottom: f64,
    pub title_gap_y: f64,
    pub diagram_margin_x: f64,
    pub footer_gap_y: f64,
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
            None => 20.0,
            Some(px) => from_px(&PX_PROFILE, px, true, 10.0),
        };
        Metrics {
            actor_margin,
            mirror_actors: config.mirror_actors(),
            show_sequence_numbers: config.show_sequence_numbers(),
            actor_radius: theme_length(theme, "zenumlActorRadius"),
            glyph_band: theme_length(theme, "zenumlGlyphBand"),
            participant_min_width: 80.0,
            participant_min_height: 40.0,
            participant_pad_x: 8.0,
            participant_pad_y: 2.0,
            participant_line_gap: 4.0,
            starter_width: 80.0,
            starter_radius: 5.0,
            glyph_classic_height: 24.0,
            group_pad_x: 10.0,
            group_pad_top: 12.0,
            group_pad_bottom: 16.0,
            group_label_gap: 8.0,
            first_row_gap: 4.0,
            message_row_gap: 16.5,
            message_label_pad_x: 25.0,
            self_loop_reach: 29.0,
            self_loop_after_gap: 14.0,
            activation_width: 15.0,
            activation_step_x: 7.0,
            activation_min_height: 24.0,
            activation_pad_bottom: 12.0,
            title_gap_y: 18.0,
            diagram_margin_x: 21.0,
            footer_gap_y: 16.0,
            empty_width: 200.0,
            empty_height: 80.0,
        }
    }
}
