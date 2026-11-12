// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/theme/dsl.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! The derivation rules of the built-in themes: small expressions over theme variables and
//! colour literals, such as `mix(primaryColor, black, 15%)`.
//!
//! ```text
//! mix(a, b, 15%)      a with 15% of b, `color-mix(in srgb, a 85%, b)`
//! lighten(a, 15%)     mix(a, white, 15%)
//! darken(a, 15%)      mix(a, black, 15%)
//! lightenHsl(a, 5%)   a with 5 added to its HSL lightness, clamped (khroma's `lighten`)
//! darkenHsl(a, 5%)    the same, subtracting 5 (khroma's `darken`)
//! alpha(a, 80%)       a at 80% opacity
//! contrast(bg, a, b)  a, unless it misses AA on bg and b reads better
//! invert(a)           the sRGB inverse
//! adjust(a, 5, -5, 0) 5, -5 and 0 added to a's red, green and blue, each clamped
//! adjustHue(a, 30)    a with its HSL hue turned by 30 degrees
//! ifSet(v, b)         the variable v when the author sets it, else b
//! literal(a)          a's computed colour as a literal, so a hue turn or a palette read writes
//!                     the value a theme would pin
//! inline(v)           the variable v as the theme wrote it (its value or rule), CSS included,
//!                     with no alias of its own; the author's override of v is not read
//! inline(v, b)        the same when the theme wrote v (its spec or a diagram table's family
//!                     entry), else b
//! ```
//!
//! `cScale3`, `bkgColorArray2` and any other palette name with a slot number read that entry
//! of the palette, as a literal colour, except `seriesColorArray<n>`, which reads as the theme
//! wrote the entry. A series entry the theme leaves out is v12 theme-base's derivation from
//! the base colours (`BASE_SERIES`); past that, and past the end of any other palette, the
//! read is `currentColor`.
//!
//! Rules come from the theme specs and the diagrams' theme tables only, never from a diagram
//! source or its options, so a rule that does not parse is a bug in naiad's data.

/// A rule's functions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fn {
    Mix,
    Lighten,
    Darken,
    LightenHsl,
    DarkenHsl,
    Alpha,
    Contrast,
    Invert,
    Adjust,
    AdjustHue,
    IfSet,
    Literal,
    Inline,
    Slot,
}

impl Fn {
    fn of(name: &str) -> Option<(Fn, usize)> {
        Some(match name {
            "mix" => (Fn::Mix, 3),
            "lighten" => (Fn::Lighten, 2),
            "darken" => (Fn::Darken, 2),
            "lightenHsl" => (Fn::LightenHsl, 2),
            "darkenHsl" => (Fn::DarkenHsl, 2),
            "alpha" => (Fn::Alpha, 2),
            "contrast" => (Fn::Contrast, 3),
            "invert" => (Fn::Invert, 1),
            "adjust" => (Fn::Adjust, 4),
            "adjustHue" => (Fn::AdjustHue, 2),
            "ifSet" => (Fn::IfSet, 2),
            "literal" => (Fn::Literal, 1),
            "inline" => (Fn::Inline, 1),
            "slot" => (Fn::Slot, 3),
            _ => return None,
        })
    }
}

/// A parsed rule.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Expr {
    /// `15%`.
    Pct(f64),
    /// `-5`.
    Num(f64),
    /// `#ececfe`.
    Lit(String),
    /// A theme variable, a palette slot (`cScale3`) or a colour name.
    Ref(String),
    /// A function call.
    Call(Fn, Vec<Expr>),
}

enum Token<'a> {
    Word(&'a str),
    Hex(&'a str),
    Pct(f64),
    Sym(u8),
    Num(f64),
}

/// `\d{1,max_int}(?:\.\d{1,4})?` at the start of `s`: its length.
fn decimal(s: &[u8], max_int: usize) -> Option<usize> {
    let int = s
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .count()
        .min(max_int);
    if int == 0 {
        return None;
    }
    if s.get(int) == Some(&b'.') {
        let frac = s[int + 1..]
            .iter()
            .take_while(|c| c.is_ascii_digit())
            .count()
            .min(4);
        if frac > 0 {
            return Some(int + 1 + frac);
        }
    }
    Some(int)
}

/// `RE_TOKEN` (sticky) at `at`: the token and where the next one starts.
fn token(src: &str, at: usize) -> Option<(Token<'_>, usize)> {
    let b = src.as_bytes();
    let mut i = at;
    while i < b.len() && crate::preprocess::is_space(b[i] as char) && b[i].is_ascii() {
        i += 1;
    }
    let rest = &b[i..];
    let c = *rest.first()?;
    if c.is_ascii_alphabetic() {
        let n = 1 + rest[1..]
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_' || **c == b'-')
            .count()
            .min(63);
        return Some((Token::Word(&src[i..i + n]), i + n));
    }
    if c == b'#' {
        let n = rest[1..]
            .iter()
            .take_while(|c| c.is_ascii_hexdigit())
            .count()
            .min(8);
        if n >= 3 {
            return Some((Token::Hex(&src[i..i + 1 + n]), i + 1 + n));
        }
    }
    if let Some(n) = decimal(rest, 3)
        && rest.get(n) == Some(&b'%')
    {
        return Some((Token::Pct(src[i..i + n].parse().ok()?), i + n + 1));
    }
    if matches!(c, b'(' | b')' | b',') {
        return Some((Token::Sym(c), i + 1));
    }
    let sign = usize::from(matches!(c, b'+' | b'-'));
    let n = decimal(&rest[sign..], 3)?;
    Some((Token::Num(src[i..i + sign + n].parse().ok()?), i + sign + n))
}

/// Parses a rule.
///
/// # Panics
///
/// On a rule upstream's parser rejects: rules are naiad's own data.
pub(super) fn parse_rule(source: &str) -> Expr {
    let mut at = 0;
    let e = expr(source, &mut at, 0);
    assert!(
        source[at..].trim().is_empty(),
        "theme rule {source:?}: unexpected text at {at}"
    );
    e
}

fn expr(src: &str, at: &mut usize, depth: usize) -> Expr {
    let fail = |why: &str, at: usize| -> ! { panic!("theme rule {src:?}: {why} at {at}") };
    if depth > 8 {
        fail("nested too deep", *at);
    }
    let Some((t, next)) = token(src, *at) else {
        fail("expected a value", *at)
    };
    *at = next;
    let word = match t {
        Token::Pct(v) => return Expr::Pct(v),
        Token::Num(v) => return Expr::Num(v),
        Token::Hex(h) => return Expr::Lit(h.to_owned()),
        Token::Sym(_) => fail("expected a value", *at),
        Token::Word(w) => w,
    };
    if !matches!(token(src, *at), Some((Token::Sym(b'('), _))) {
        return Expr::Ref(word.to_owned());
    }
    let Some((f, arity)) = Fn::of(word) else {
        fail("unknown function", *at)
    };
    *at = token(src, *at).map_or(*at, |(_, n)| n);
    let mut args = Vec::new();
    loop {
        args.push(expr(src, at, depth + 1));
        match token(src, *at) {
            Some((Token::Sym(b')'), n)) => {
                *at = n;
                break;
            }
            Some((Token::Sym(b','), n)) => *at = n,
            _ => fail("expected , or )", *at),
        }
    }
    // `inline` takes an optional fallback, `inline(v, b)`.
    if args.len() != arity && !(f == Fn::Inline && args.len() == 2) {
        fail("wrong number of arguments", *at);
    }
    Expr::Call(f, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rules() {
        assert_eq!(
            parse_rule("mix(primaryColor, #000, 12.5%)"),
            Expr::Call(
                Fn::Mix,
                vec![
                    Expr::Ref("primaryColor".into()),
                    Expr::Lit("#000".into()),
                    Expr::Pct(12.5)
                ]
            )
        );
        assert_eq!(
            parse_rule("adjust(a, -5, 5, 0)"),
            Expr::Call(
                Fn::Adjust,
                vec![
                    Expr::Ref("a".into()),
                    Expr::Num(-5.0),
                    Expr::Num(5.0),
                    Expr::Num(0.0)
                ]
            )
        );
    }
}
