// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/layout/measure.ts` (the `px` units; the
// `cell` units are ASCII output, which naiad does not have for ZenUML).
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Measuring: the fonts, `measureText`, the Core text widths and the Core label formats.

use std::cell::Cell;

use naiad_core::jsnum;
use naiad_core::preprocess::{is_space, js_trim};
use naiad_core::text::{
    Font, LabelBox, LabelOptions, LabelSource, Measurer, RunAttrs, Style, layout_label_with,
};
use naiad_core::theme::Theme;

use super::metrics::COMMENT_CODE_PADDING;
use crate::emoji::resolve_emoji;
use crate::model::Call;

/// The measuring context: the theme's fonts and inline spans, the render's measurer and the
/// work budget of the layout.
pub(crate) struct Ctx<'a> {
    pub theme: &'a Theme,
    pub measurer: &'a dyn Measurer,
    work: Cell<f64>,
    limit: f64,
    over: Cell<bool>,
}

/// The four fonts the diagram draws with.
pub(crate) struct Fonts {
    pub main: Font,
    pub small: Font,
    pub bold: Font,
    pub title: Font,
}

const WEIGHT_NORMAL: u16 = 400;

/// Which width policy of Core a text is measured with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// Rounded, when sizing participant gaps.
    ColumnGap,
    /// Unrounded, for an individual SVG label.
    Svg,
}

impl<'a> Ctx<'a> {
    pub fn new(theme: &'a Theme, measurer: &'a dyn Measurer) -> Self {
        Ctx {
            theme,
            measurer,
            work: Cell::new(0.0),
            limit: theme.limits().max_layout_work,
            over: Cell::new(false),
        }
    }

    /// Counts `steps` of layout work; the layout stops once the budget is spent.
    pub fn spend(&self, steps: usize) {
        let work = self.work.get() + steps as f64;
        self.work.set(work);
        if work > self.limit {
            self.over.set(true);
        }
    }

    /// Whether the layout spent more than its budget (`maxLayoutWork`).
    pub fn over(&self) -> bool {
        self.over.get()
    }

    /// `measureText`: the label (its `[name]` shortcodes resolved) read as upstream reads it,
    /// laid out in `font` within `max_width`.
    pub fn measure(&self, text: &str, font: &Font, max_width: f64) -> LabelBox {
        self.measure_with(text, font, max_width, true)
    }

    /// `measureText` with no width limit.
    pub fn measure_free(&self, text: &str, font: &Font) -> LabelBox {
        self.measure(text, font, f64::INFINITY)
    }

    /// `measureText` with no width limit, for a text whose shortcodes are resolved already.
    pub fn measure_resolved(&self, text: &str, font: &Font) -> LabelBox {
        self.measure_with(text, font, f64::INFINITY, false)
    }

    fn measure_with(&self, text: &str, font: &Font, max_width: f64, emoji: bool) -> LabelBox {
        let resolved;
        let text = if emoji {
            resolved = resolve_emoji(text);
            resolved.as_str()
        } else {
            text
        };
        let source: LabelSource = self.theme.read_label(text, false);
        layout_label_with(
            &source.text,
            font,
            max_width,
            self.measurer,
            LabelOptions {
                inline: Some(self.theme.inline()),
                markup: source.markup,
                ..LabelOptions::default()
            },
        )
    }

    /// `zenumlFonts` in px: the family and size from the theme.
    pub fn fonts(&self) -> Fonts {
        let family = self.theme.value("zenumlFontFamily");
        let base = self.theme.number("fontSize");
        let size = if base.is_finite() && base > 0.0 {
            base
        } else {
            14.0
        };
        let small = jsnum::max(11.0, jsnum::round(size * 0.85));
        let font = |size: f64| Font {
            family: family.clone(),
            size,
            weight: WEIGHT_NORMAL,
        };
        Fonts {
            main: font(size + 1.0),
            small: font(small),
            bold: font(size),
            title: font(size),
        }
    }

    /// `coreTextWidth`: Core has two width policies, unrounded for individual SVG labels and
    /// rounded after measuring a whole call when sizing participant gaps.
    pub fn core_text_width(&self, text: &str, font: &Font, purpose: Purpose) -> f64 {
        let trimmed = js_trim(text);
        if trimmed.is_empty() {
            return 0.0;
        }
        let width = self.measurer.width(trimmed, font, Style::NONE);
        match purpose {
            Purpose::ColumnGap => jsnum::round(width),
            Purpose::Svg => width,
        }
    }
}

/// A fragment's tab text: the (small-caps) text, its font size and its width.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FragmentText {
    pub text: String,
    pub font_size: f64,
    pub width: f64,
}

/// `measureFragmentText`: the label in small caps, or as written.
pub(crate) fn measure_fragment_text(
    label: &str,
    font: &Font,
    ctx: &Ctx<'_>,
    small_caps: bool,
) -> FragmentText {
    // Match the scale of synthesized small caps with ordinary uppercase glyphs.
    let text = if small_caps {
        label.to_uppercase()
    } else {
        label.to_owned()
    };
    let font_size = if small_caps {
        jsnum::round(font.size * 70.0) / 100.0
    } else {
        font.size
    };
    let width = ctx.core_text_width(
        &text,
        &Font {
            size: font_size,
            ..font.clone()
        },
        Purpose::Svg,
    );
    FragmentText {
        text,
        font_size,
        width,
    }
}

/// One drawn run of a comment line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CommentRun {
    pub text: String,
    pub style: Style,
    pub width: f64,
    pub attrs: RunAttrs,
    pub is_box: bool,
    pub isolated: bool,
    pub dx: f64,
}

/// A code span's background: where it starts on its line and how wide it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CodeBox {
    pub x: f64,
    pub width: f64,
}

/// A comment's label: the Core comment layout with its code spans measured as literals.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CommentBox {
    /// The label as laid out, for a comment drawn as a plain label.
    pub base: LabelBox,
    pub lines: Vec<Vec<CommentRun>>,
    pub indents: Vec<f64>,
    pub width: f64,
    pub code_boxes: Option<Vec<Vec<CodeBox>>>,
    pub has_box: bool,
}

fn comment_run(run: &naiad_core::text::Run) -> CommentRun {
    CommentRun {
        text: run.text.clone(),
        style: run.style,
        width: run.width,
        attrs: run.attrs,
        is_box: run.is_box(),
        isolated: false,
        dx: 0.0,
    }
}

/// `measureCoreComment`: SVG comments use the native, sanitised Markdown label reader.
pub(crate) fn measure_core_comment(text: &str, font: &Font, ctx: &Ctx<'_>) -> CommentBox {
    let source = ctx.theme.read_label(text, true);
    let base = layout_label_with(
        &source.text,
        font,
        f64::INFINITY,
        ctx.measurer,
        LabelOptions {
            markup: source.markup,
            ..LabelOptions::default()
        },
    );
    let has_box = base
        .lines
        .iter()
        .any(|line| line.iter().any(|r| r.is_box()));
    let any_mono = base
        .lines
        .iter()
        .any(|line| line.iter().any(|r| r.style.has(Style::MONO)));
    if has_box || !any_mono {
        return CommentBox {
            lines: base
                .lines
                .iter()
                .map(|l| l.iter().map(comment_run).collect())
                .collect(),
            indents: base.indents.clone(),
            width: base.width,
            code_boxes: None,
            has_box,
            base,
        };
    }
    let mut code_boxes = Vec::new();
    let mut widths = Vec::new();
    let mut lines = Vec::new();
    for (index, line) in base.lines.iter().enumerate() {
        let mut runs = Vec::new();
        let mut backgrounds = Vec::new();
        let mut x = base.indents.get(index).copied().unwrap_or(0.0);
        let mut pending = 0.0;
        for run in line {
            if run.text.is_empty() && !run.is_box() {
                continue;
            }
            if !run.style.has(Style::MONO) {
                let mut r = comment_run(run);
                if pending != 0.0 {
                    r.dx = pending;
                }
                runs.push(r);
                x += run.width;
                pending = 0.0;
                continue;
            }
            // The literal run: no monospace family, no monospace style.
            let style = Style(run.style.0 & !Style::MONO.0);
            let width = ctx.measurer.width(&run.text, font, style);
            let start = x;
            runs.push(CommentRun {
                text: run.text.clone(),
                style,
                width,
                attrs: run.attrs,
                is_box: false,
                isolated: true,
                dx: pending + COMMENT_CODE_PADDING,
            });
            x += 2.0 * COMMENT_CODE_PADDING + width;
            pending = COMMENT_CODE_PADDING;
            backgrounds.push(CodeBox {
                x: start,
                width: x - start,
            });
        }
        code_boxes.push(backgrounds);
        widths.push(x);
        lines.push(runs);
    }
    let width = widths.iter().fold(0.0, |acc, &w| jsnum::max(acc, w));
    CommentBox {
        indents: base.indents.clone(),
        lines,
        width,
        code_boxes: Some(code_boxes),
        has_box: false,
        base,
    }
}

/// From ZenUML Core `src/utils/StringUtil.ts`, `formatText`. Keep the original spelling in the
/// AST and use formatted signatures for pixel layout only.
fn format_core_text(text: &str) -> String {
    // `\s+` collapsed to one space.
    let mut collapsed = String::with_capacity(text.len());
    let mut in_space = false;
    for ch in text.chars() {
        if is_space(ch) {
            if !in_space {
                collapsed.push(' ');
            }
            in_space = true;
        } else {
            collapsed.push(ch);
            in_space = false;
        }
    }
    // ` ?([,;.]) ?` becomes the punctuation.
    let chars: Vec<char> = collapsed.chars().collect();
    let punct = |c: char| matches!(c, ',' | ';' | '.');
    let mut second = String::with_capacity(collapsed.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == ' ' && chars.get(i + 1).copied().is_some_and(punct) {
            second.push(chars[i + 1]);
            i += 2;
            if chars.get(i) == Some(&' ') {
                i += 1;
            }
        } else if punct(c) {
            second.push(c);
            i += 1;
            if chars.get(i) == Some(&' ') {
                i += 1;
            }
        } else {
            second.push(c);
            i += 1;
        }
    }
    // ` ?(\() ?| ?(\))` becomes the parenthesis.
    let chars: Vec<char> = second.chars().collect();
    let mut third = String::with_capacity(second.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if (c == ' ' && next == Some('(')) || c == '(' {
            third.push('(');
            i += if c == ' ' { 2 } else { 1 };
            if chars.get(i) == Some(&' ') {
                i += 1;
            }
        } else if (c == ' ' && next == Some(')')) || c == ')' {
            third.push(')');
            i += if c == ' ' { 2 } else { 1 };
        } else {
            third.push(c);
            i += 1;
        }
    }
    third.trim_end_matches(is_space).to_owned()
}

/// `formatSyncLabel`: a synchronous call label as `method(args)`, or `method`.
pub(crate) fn format_sync_label(method: &str, args: Option<&str>) -> String {
    match args {
        None => method.to_owned(),
        Some(args) => format_core_text(&format!("{method}({args})")),
    }
}

/// `formatCreateLabel`: a creation label with the display parameters of the target renderer.
pub(crate) fn format_create_label(args: Option<&str>) -> String {
    let formatted = format_core_text(&format!("({})", args.unwrap_or("")));
    let chars: Vec<char> = formatted.chars().collect();
    let label: String = if chars.len() >= 2 {
        chars[1..chars.len() - 1].iter().collect()
    } else {
        String::new()
    };
    format!(
        "\u{ab}{}\u{bb}",
        if label.is_empty() { "create" } else { &label }
    )
}

/// Whether a call draws an implicit return for its assignment: ZenUML draws one for every
/// assigned call except a self call, labelled with the variable name only.
pub(crate) fn assignment_return(call: &Call) -> Option<&str> {
    match &call.assignee {
        Some(a) if call.from != call.to => Some(a.as_str()),
        _ => None,
    }
}
