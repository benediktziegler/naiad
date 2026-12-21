// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/emoji.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! ZenUML emoji shortcodes (`[rocket]`), as `@zenuml/core` 4.17.0 draws them: its built-in
//! table, the one it uses when no icon registry is connected.

use naiad_core::preprocess::js_trim;

/// The built-in shortcodes and their glyphs.
const EMOJI: [(&str, &str); 93] = [
    ("check", "✅"),
    ("x", "❌"),
    ("warning", "⚠️"),
    ("exclamation", "❗"),
    ("question", "❓"),
    ("bulb", "💡"),
    ("eyes", "👀"),
    ("rocket", "🚀"),
    ("fire", "🔥"),
    ("zap", "⚡"),
    ("boom", "💥"),
    ("sparkles", "✨"),
    ("tada", "🎉"),
    ("confetti_ball", "🎊"),
    ("lock", "🔒"),
    ("unlock", "🔓"),
    ("key", "🔑"),
    ("gear", "⚙️"),
    ("hammer", "🔨"),
    ("wrench", "🔧"),
    ("package", "📦"),
    ("email", "📧"),
    ("link", "🔗"),
    ("clipboard", "📋"),
    ("bookmark", "🔖"),
    ("speech_balloon", "💬"),
    ("thought_balloon", "💭"),
    ("bell", "🔔"),
    ("megaphone", "📣"),
    ("cloud", "☁️"),
    ("sun", "☀️"),
    ("star", "⭐"),
    ("globe", "🌐"),
    ("arrow_right", "➡️"),
    ("arrow_left", "⬅️"),
    ("arrow_up", "⬆️"),
    ("arrow_down", "⬇️"),
    ("wave", "👋"),
    ("thumbsup", "👍"),
    ("thumbsdown", "👎"),
    ("computer", "💻"),
    ("iphone", "📱"),
    ("robot", "🤖"),
    ("bug", "🐛"),
    ("database", "🗄️"),
    ("server", "🖥️"),
    ("api", "🔌"),
    ("gateway", "🚪"),
    ("queue", "📬"),
    ("cache", "⚡"),
    ("service", "⚙️"),
    ("processor", "🔄"),
    ("store", "🏪"),
    ("worker", "👷"),
    ("container", "📦"),
    ("network", "🌐"),
    ("chart", "📊"),
    ("chart_with_upwards_trend", "📈"),
    ("chart_with_downwards_trend", "📉"),
    ("inbox_tray", "📥"),
    ("outbox_tray", "📤"),
    ("file_folder", "📁"),
    ("hourglass", "⏳"),
    ("clock", "🕐"),
    ("stopwatch", "⏱️"),
    ("heavy_check_mark", "✔️"),
    ("heavy_multiplication_x", "✖️"),
    ("red", "🔴"),
    ("red_circle", "🔴"),
    ("green_circle", "🟢"),
    ("blue_circle", "🔵"),
    ("white_circle", "⚪"),
    ("black_circle", "⚫"),
    ("heart", "❤️"),
    ("shield", "🛡️"),
    ("coffee", "☕"),
    ("pizza", "🍕"),
    ("car", "🚗"),
    ("bus", "🚌"),
    ("airplane", "✈️"),
    ("ship", "🚢"),
    ("floppy_disk", "💾"),
    ("cd", "💿"),
    ("satellite", "🛰️"),
    ("factory", "🏭"),
    ("hospital", "🏥"),
    ("bank", "🏦"),
    ("construction", "🚧"),
    ("recycle", "♻️"),
    ("receipt", "🧾"),
    ("cart", "🛒"),
    ("cylinder", "🪨"),
    ("dollar", "💵"),
];

fn lookup(name: &str) -> Option<&'static str> {
    EMOJI
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, glyph)| *glyph)
}

/// The glyph of a shortcode, or the shortcode itself when it is not known (ZenUML draws it as
/// text).
pub(crate) fn emoji_glyph(name: &str) -> String {
    lookup(name).unwrap_or(name).to_owned()
}

/// `text` with each `[name]` or `[a, b]` whose names include a known shortcode (or a `:name:`
/// one) replaced by the glyphs; any other bracket text stays as written.
pub(crate) fn resolve_emoji(text: &str) -> String {
    if !text.contains('[') {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '[' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        // No `[` inside, as in the lexer: each scan stops at the next `[`.
        let mut j = i + 1;
        while j < chars.len() && !matches!(chars[j], '[' | ']' | '\n') {
            j += 1;
        }
        if j == i + 1 || j >= chars.len() || chars[j] != ']' {
            out.push('[');
            i += 1;
            continue;
        }
        let inner: String = chars[i + 1..j].iter().collect();
        let whole: String = chars[i..=j].iter().collect();
        out.push_str(&resolve_shortcodes(&inner).unwrap_or(whole));
        i = j + 1;
    }
    out
}

fn resolve_shortcodes(inner: &str) -> Option<String> {
    let mut glyphs = String::new();
    for value in inner.split(',').map(js_trim) {
        if value.len() > 2 && value.starts_with(':') && value.ends_with(':') {
            glyphs.push_str(&emoji_glyph(&value[1..value.len() - 1]));
        // Red is the only built-in emoji whose bare name is a Core text style.
        } else if value != "red"
            && let Some(glyph) = lookup(value)
        {
            glyphs.push_str(glyph);
        }
    }
    (!glyphs.is_empty()).then_some(glyphs)
}
