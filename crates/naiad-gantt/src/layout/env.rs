// Ported from @mermaid-js/diagram-gantt 13.0.0-alpha.2, `src/layout/env.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! What the layout reads from the config and the theme, and how it measures labels.

use naiad_core::jsnum;
use naiad_core::text::{
    Font, Inline, LabelBox, LabelOptions, Measurer, Style, font_size_px, layout_label_with,
};
use naiad_core::theme::Theme;
use naiad_core::{Diagnostic, Range};
use serde_json::Value;

use super::metrics as m;
use crate::config::{GanttConfig, given};

/// A `gantt.*` value the layout cannot honour: it uses the default instead.
pub const GANTT_CONFIG_IGNORED: &str = "GANTT_CONFIG_IGNORED";

fn ignored(warnings: &mut Vec<Diagnostic>, path: &str, fallback: &str, why: &str) {
    warnings.push(Diagnostic::warning(
        GANTT_CONFIG_IGNORED,
        format!("Ignored gantt.{path}: {why}; using {fallback}"),
        Range::default(),
    ));
}

/// A config length: a finite number at least `min`, else the default (with a warning when
/// set).
fn length_of(
    value: &Option<Value>,
    fallback: f64,
    path: &str,
    warnings: &mut Vec<Diagnostic>,
    min: f64,
) -> f64 {
    let Some(v) = given(value) else {
        return fallback;
    };
    if let Value::Number(n) = v
        && let Some(n) = n.as_f64()
        && n.is_finite()
        && n >= min
    {
        return n;
    }
    ignored(
        warnings,
        path,
        &jsnum::to_string(fallback),
        &format!("it is not a number of at least {}", jsnum::to_string(min)),
    );
    fallback
}

/// A font size: a number, or a CSS size v12 wrote into `font-size`.
fn size_of(
    value: &Option<Value>,
    fallback: f64,
    base: f64,
    path: &str,
    warnings: &mut Vec<Diagnostic>,
) -> f64 {
    let Some(v) = given(value) else {
        return fallback;
    };
    let px = match v {
        Value::Number(n) => n
            .as_f64()
            .and_then(|n| font_size_px(&jsnum::to_string(n), base)),
        Value::String(s) => font_size_px(s, base),
        _ => None,
    };
    match px {
        Some(px) if px.is_finite() && px > 0.0 => px,
        _ => {
            ignored(
                warnings,
                path,
                &jsnum::to_string(fallback),
                "it is not a font size",
            );
            fallback
        }
    }
}

fn text_of(value: &Option<Value>) -> Option<String> {
    match given(value) {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    }
}

/// The fonts of the chart's texts.
#[derive(Debug, Clone)]
pub struct Fonts {
    /// Task labels.
    pub task: Font,
    /// Section titles.
    pub section: Font,
    /// Tick labels.
    pub tick: Font,
    /// The title.
    pub title: Font,
    /// `vert` labels.
    pub vert: Font,
}

/// The layout's settings.
pub struct Env<'a> {
    /// `titleTopMargin`.
    pub title_top_margin: f64,
    /// `barHeight`.
    pub bar_height: f64,
    /// `barGap`.
    pub bar_gap: f64,
    /// `topPadding`.
    pub top_padding: f64,
    /// `rightPadding`.
    pub right_padding: f64,
    /// `leftPadding`.
    pub left_padding: f64,
    /// `gridLineStartPadding`.
    pub grid_line_start_padding: f64,
    /// `numberSectionStyles`, at least 1.
    pub number_section_styles: f64,
    /// `fontSize`.
    pub font_size: f64,
    /// `sectionFontSize`.
    pub section_font_size: f64,
    /// `axisFormat`.
    pub axis_format: Option<String>,
    /// `tickInterval`.
    pub tick_interval: Option<String>,
    /// `weekday`.
    pub weekday: Option<String>,
    /// `topAxis`.
    pub top_axis: bool,
    /// `displayMode: compact`.
    pub compact: bool,
    /// The chart's width.
    pub width: f64,
    /// The fonts.
    pub fonts: Fonts,
    measurer: &'a dyn Measurer,
    inline: &'a Inline,
}

/// `&`, `<` and a `\` before `n` escaped: task labels are plain text, as v12 drew them. Entity
/// codes are decoded first: the parser hands `#35;` on as `&#35;`, which draws `#`, and the `<`
/// of a `#lt;` is plain text like a typed one.
fn literal(text: &str) -> String {
    let text = naiad_core::text::decode_entities(text);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '\\' if chars.peek() == Some(&'n') => out.push_str("&#92;"),
            c => out.push(c),
        }
    }
    out
}

/// v12 `common.lineBreakRegex` (`<br>`, `<br/>`, `</br>`, any case): the pieces between.
fn split_breaks(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'<' {
            let mut j = i + 1;
            if b.get(j) == Some(&b'/') {
                j += 1;
            }
            if b.len() >= j + 2 && b[j..j + 2].eq_ignore_ascii_case(b"br") {
                j += 2;
                let rest = &text[j..];
                let blank = rest.len()
                    - rest
                        .trim_start_matches(|c: char| naiad_core::preprocess::is_space(c))
                        .len();
                j += blank;
                if b.get(j) == Some(&b'/') {
                    j += 1;
                }
                if b.get(j) == Some(&b'>') {
                    out.push(&text[from..i]);
                    from = j + 1;
                    i = j + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.push(&text[from..]);
    out
}

impl<'a> Env<'a> {
    /// Reads the config and theme.
    pub fn new(
        config: &GanttConfig,
        theme: &'a Theme,
        measurer: &'a dyn Measurer,
        warnings: &mut Vec<Diagnostic>,
    ) -> Self {
        let base = theme.number("fontSize");
        let family = theme.value("fontFamily");
        let font_size = size_of(&config.font_size, m::FONT_SIZE, base, "fontSize", warnings);
        let section_font_size = size_of(
            &config.section_font_size,
            m::SECTION_FONT_SIZE,
            base,
            "sectionFontSize",
            warnings,
        );
        let font = |size: f64| Font {
            family: family.clone(),
            size,
            weight: m::WEIGHT_NORMAL,
        };
        let mut width = m::WIDTH;
        if config.use_width.is_some() {
            width = length_of(&config.use_width, width, "useWidth", warnings, 0.0);
        }
        let fonts = Fonts {
            task: font(font_size),
            section: font(section_font_size),
            tick: font(m::TICK_FONT_SIZE),
            title: font(m::TITLE_FONT_SIZE),
            vert: font(m::VERT_FONT_SIZE),
        };
        let mut len = |v: &Option<Value>, d: f64, path: &str| length_of(v, d, path, warnings, 0.0);
        let title_top_margin = len(
            &config.title_top_margin,
            m::TITLE_TOP_MARGIN,
            "titleTopMargin",
        );
        let bar_height = len(&config.bar_height, m::BAR_HEIGHT, "barHeight");
        let bar_gap = len(&config.bar_gap, m::BAR_GAP, "barGap");
        let top_padding = len(&config.top_padding, m::TOP_PADDING, "topPadding");
        let right_padding = len(&config.right_padding, m::RIGHT_PADDING, "rightPadding");
        let left_padding = len(&config.left_padding, m::LEFT_PADDING, "leftPadding");
        let grid_line_start_padding = len(
            &config.grid_line_start_padding,
            m::GRID_LINE_START_PADDING,
            "gridLineStartPadding",
        );
        let number_section_styles = length_of(
            &config.number_section_styles,
            m::NUMBER_SECTION_STYLES,
            "numberSectionStyles",
            warnings,
            1.0,
        )
        .floor();
        Self {
            title_top_margin,
            bar_height,
            bar_gap,
            top_padding,
            right_padding,
            left_padding,
            grid_line_start_padding,
            number_section_styles,
            font_size,
            section_font_size,
            axis_format: text_of(&config.axis_format),
            tick_interval: text_of(&config.tick_interval),
            weekday: text_of(&config.weekday),
            top_axis: matches!(given(&config.top_axis), Some(Value::Bool(true))),
            compact: matches!(given(&config.display_mode), Some(Value::String(s)) if s == "compact"),
            width,
            fonts,
            measurer,
            inline: theme.inline(),
        }
    }

    /// The measurer.
    pub fn measurer(&self) -> &dyn Measurer {
        self.measurer
    }

    fn measure(&self, raw: &str, font: &Font, style: Style) -> LabelBox {
        layout_label_with(
            raw,
            font,
            f64::INFINITY,
            self.measurer,
            LabelOptions {
                inline: Some(self.inline),
                style,
                ..LabelOptions::default()
            },
        )
    }

    /// A label shown as written.
    pub fn label(&self, text: &str, font: &Font, style: Style) -> LabelBox {
        self.measure(&literal(text), font, style)
    }

    /// A section title: v12 broke it at `<br>`, and showed the rest as written.
    pub fn section_label(&self, text: &str) -> LabelBox {
        let joined = split_breaks(text)
            .into_iter()
            .map(literal)
            .collect::<Vec<_>>()
            .join("<br>");
        self.measure(&joined, &self.fonts.section, Style::NONE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_at_v12_breaks() {
        assert_eq!(
            split_breaks("a<br>b</BR >c<br/>d<br  />e<b>"),
            vec!["a", "b", "c", "d", "e<b>"]
        );
        assert_eq!(literal("a&b<c\\n\\x"), "a&amp;b&lt;c&#92;n\\x");
        assert_eq!(literal("&#35;&lt;b&gt;"), "#&lt;b>");
    }
}
