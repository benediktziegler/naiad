// Ported from @mermaid-js/core 13.0.0-alpha.2, `src/theme/color.ts` and `src/theme/named.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Colour maths for theme derivation, without khroma: parsing CSS colours, mixing as
//! `color-mix(in srgb, …)` does (premultiplied alpha), khroma's HSL steps and WCAG contrast.

/// A colour's channels: red, green and blue in 0–255, and alpha in 0–1.
pub type Rgba = [f64; 4];

/// CSS named colours (CSS Color 4), packed as `name` + six hex digits.
const NAMED: &str = "alicebluef0f8ff antiquewhitefaebd7 aqua00ffff aquamarine7fffd4 azuref0ffff beigef5f5dc bisqueffe4c4 black000000 blanchedalmondffebcd blue0000ff blueviolet8a2be2 browna52a2a burlywooddeb887 cadetblue5f9ea0 chartreuse7fff00 chocolated2691e coralff7f50 cornflowerblue6495ed cornsilkfff8dc crimsondc143c cyan00ffff darkblue00008b darkcyan008b8b darkgoldenrodb8860b darkgraya9a9a9 darkgreen006400 darkkhakibdb76b darkmagenta8b008b darkolivegreen556b2f darkorangeff8c00 darkorchid9932cc darkred8b0000 darksalmone9967a darkseagreen8fbc8f darkslateblue483d8b darkslategray2f4f4f darkturquoise00ced1 darkviolet9400d3 deeppinkff1493 deepskyblue00bfff dimgray696969 dodgerblue1e90ff firebrickb22222 floralwhitefffaf0 forestgreen228b22 fuchsiaff00ff gainsborodcdcdc ghostwhitef8f8ff goldffd700 goldenroddaa520 gray808080 green008000 greenyellowadff2f honeydewf0fff0 hotpinkff69b4 indianredcd5c5c indigo4b0082 ivoryfffff0 khakif0e68c lavendere6e6fa lavenderblushfff0f5 lawngreen7cfc00 lemonchiffonfffacd lightblueadd8e6 lightcoralf08080 lightcyane0ffff lightgoldenrodyellowfafad2 lightgrayd3d3d3 lightgreen90ee90 lightpinkffb6c1 lightsalmonffa07a lightseagreen20b2aa lightskyblue87cefa lightslategray778899 lightsteelblueb0c4de lightyellowffffe0 lime00ff00 limegreen32cd32 linenfaf0e6 magentaff00ff maroon800000 mediumaquamarine66cdaa mediumblue0000cd mediumorchidba55d3 mediumpurple9370db mediumseagreen3cb371 mediumslateblue7b68ee mediumspringgreen00fa9a mediumturquoise48d1cc mediumvioletredc71585 midnightblue191970 mintcreamf5fffa mistyroseffe4e1 moccasinffe4b5 navajowhiteffdead navy000080 oldlacefdf5e6 olive808000 olivedrab6b8e23 orangeffa500 orangeredff4500 orchidda70d6 palegoldenrodeee8aa palegreen98fb98 paleturquoiseafeeee palevioletreddb7093 papayawhipffefd5 peachpuffffdab9 perucd853f pinkffc0cb plumdda0dd powderblueb0e0e6 purple800080 rebeccapurple663399 redff0000 rosybrownbc8f8f royalblue4169e1 saddlebrown8b4513 salmonfa8072 sandybrownf4a460 seagreen2e8b57 seashellfff5ee siennaa0522d silverc0c0c0 skyblue87ceeb slateblue6a5acd slategray708090 snowfffafa springgreen00ff7f tand2b48c teal008080 thistled8bfd8 turquoise40e0d0 violetee82ee wheatf5deb3 whiteffffff whitesmokef5f5f5 yellowffff00 yellowgreen9acd32";

fn named_hex(name: &str) -> Option<&'static str> {
    let grey;
    let name = if name.contains("grey") {
        grey = name.replace("grey", "gray");
        grey.as_str()
    } else {
        name
    };
    NAMED.split(' ').find_map(|e| {
        let (n, h) = e.split_at(e.len() - 6);
        (n == name).then_some(h)
    })
}

/// The channels of 3, 4, 6 or 8 hex digits (checked by the caller).
fn hex(digits: &str) -> Rgba {
    let d = digits.as_bytes();
    let short = d.len() < 6;
    let digit = |c: u8| f64::from(char::from(c).to_digit(16).unwrap_or(0));
    let at = |i: usize| {
        if short {
            digit(d[i]) * 17.0
        } else {
            digit(d[2 * i]) * 16.0 + digit(d[2 * i + 1])
        }
    };
    [
        at(0),
        at(1),
        at(2),
        if matches!(d.len(), 4 | 8) {
            at(3) / 255.0
        } else {
            1.0
        },
    ]
}

/// `^([+-]?(?:\d{1,10}(?:\.\d{1,10})?|\.\d{1,10}))(%|deg)?$`, case-insensitive.
fn number_and_unit(raw: &str) -> Option<(f64, &str)> {
    let lower_unit = |s: &str| -> Option<usize> {
        let l = s.to_ascii_lowercase();
        if l.ends_with("deg") {
            Some(3)
        } else if l.ends_with('%') {
            Some(1)
        } else {
            Some(0)
        }
    };
    let ulen = lower_unit(raw)?;
    let (n, unit) = raw.split_at(raw.len() - ulen);
    let body = n.strip_prefix(['+', '-']).unwrap_or(n);
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    let digits = |s: &str| (1..=10).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit());
    let ok = match frac {
        None => digits(int),
        Some(f) => digits(f) && (int.is_empty() || digits(int)),
    };
    ok.then(|| (n.parse::<f64>().unwrap_or(f64::NAN), unit))
}

/// A number or percentage; `full` is what 100% means. NaN when it is neither.
fn part(raw: &str, full: f64, angle: bool) -> f64 {
    let Some((n, unit)) = number_and_unit(crate::preprocess::js_trim(raw)) else {
        return f64::NAN;
    };
    if unit == "%" {
        return if angle { f64::NAN } else { n / 100.0 * full };
    }
    if !unit.is_empty() && !angle {
        return f64::NAN;
    }
    n
}

/// `Math.min(Math.max(n, 0), max)`: NaN stays NaN, as in JavaScript.
fn clamp(n: f64, max: f64) -> f64 {
    if n.is_nan() { n } else { n.max(0.0).min(max) }
}

/// A colour's channels, or `None` for anything only CSS can compute.
pub fn parse_color(value: &str) -> Option<Rgba> {
    let trimmed = crate::preprocess::js_trim(value);
    let v: std::borrow::Cow<'_, str> =
        if trimmed.bytes().any(|c| c.is_ascii_uppercase() || c >= 0x80) {
            trimmed.to_lowercase().into()
        } else {
            trimmed.into()
        };
    if let Some(h) = v.strip_prefix('#') {
        return (matches!(h.len(), 3 | 4 | 6 | 8) && h.bytes().all(|c| c.is_ascii_hexdigit()))
            .then(|| hex(h));
    }
    if v == "transparent" {
        return Some([0.0, 0.0, 0.0, 0.0]);
    }
    if let Some(n) = named_hex(&v) {
        return Some(hex(n));
    }
    // `^(rgba?|hsla?)\(([^()]{1,100})\)$`
    let open = v.find('(')?;
    let func = &v[..open];
    if !matches!(func, "rgb" | "rgba" | "hsl" | "hsla") || !v.ends_with(')') {
        return None;
    }
    let body = &v[open + 1..v.len() - 1];
    if body.is_empty() || body.chars().count() > 100 || body.contains(['(', ')']) {
        return None;
    }
    let comma = body.contains(',');
    let (main, alpha) = if comma {
        (body, None)
    } else {
        let mut it = body.split('/');
        let main = it.next()?;
        let alpha = it.next();
        if it.next().is_some() {
            return None;
        }
        (main, alpha)
    };
    let main = crate::preprocess::js_trim(main);
    let mut list: Vec<&str> = if comma {
        split_comma(main)
    } else {
        split_space(main)
    };
    if let Some(a) = alpha {
        list.push(a);
    }
    if !(3..=4).contains(&list.len()) {
        return None;
    }
    let a = list.get(3).map_or(1.0, |x| clamp(part(x, 1.0, false), 1.0));
    let rgb: [f64; 3] = if func.starts_with("rgb") {
        [0, 1, 2].map(|i| clamp(part(list[i], 255.0, false), 255.0))
    } else {
        let hue = ((part(list[0], 0.0, true) % 360.0) + 360.0) % 360.0 / 30.0;
        let s = clamp(part(list[1], 1.0, false), 1.0);
        let l = clamp(part(list[2], 1.0, false), 1.0);
        let k = s * l.min(1.0 - l);
        [0.0, 8.0, 4.0].map(|o: f64| {
            let t = (o + hue) % 12.0;
            (l - k * (-1.0f64).max((t - 3.0).min(9.0 - t).min(1.0))) * 255.0
        })
    };
    let out = [rgb[0], rgb[1], rgb[2], a];
    (!out.iter().any(|c| c.is_nan())).then_some(out)
}

/// `split(/\s*,\s*/)`.
fn split_comma(s: &str) -> Vec<&str> {
    s.split(',')
        .map(|p| p.trim_matches(crate::preprocess::is_space))
        .collect()
}

/// `split(/\s+/)` (on a trimmed string).
fn split_space(s: &str) -> Vec<&str> {
    s.split(crate::preprocess::is_space)
        .filter(|p| !p.is_empty())
        .collect()
}

/// `color-mix(in srgb, a p, b)` with `p` the weight of `a` (0–1), premultiplied as in
/// CSS Color 5.
pub fn mix_colors(a: Rgba, b: Rgba, p: f64) -> Rgba {
    let q = 1.0 - p;
    let alpha = a[3] * p + b[3] * q;
    if alpha == 0.0 {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let ch = |i: usize| (a[i] * a[3] * p + b[i] * b[3] * q) / alpha;
    [ch(0), ch(1), ch(2), alpha]
}

/// HSL channels: hue in degrees, saturation and lightness in 0–100.
pub type Hsl = [f64; 3];

/// khroma writes HSL channels with 10 decimals; v12's colours are those strings.
fn round10(n: f64) -> f64 {
    crate::jsnum::round(n * 1e10) / 1e10
}

/// `c` as khroma's HSL channels, unrounded.
pub fn rgb_to_hsl(c: Rgba) -> Hsl {
    let (r, g, b) = (c[0] / 255.0, c[1] / 255.0, c[2] / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    let mut h = 0.0;
    let mut s = 0.0;
    if d > 0.0 {
        s = d / (1.0 - (2.0 * l - 1.0).abs());
        h = if max == r {
            ((g - b) / d + 6.0) % 6.0
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
    }
    [h * 60.0, s * 100.0, l * 100.0]
}

/// khroma's `change` of hue and lightness: the hue turned by `dh` degrees (modulo 360, sign
/// kept), the lightness moved by `dl` points and clamped to 0–100, every channel rounded to 10
/// decimals as khroma writes them.
pub fn shift_hsl(c: Hsl, dh: f64, dl: f64) -> Hsl {
    [
        round10(if dh == 0.0 { c[0] } else { (c[0] + dh) % 360.0 }),
        round10(c[1]),
        round10(clamp(c[2] + dl, 100.0)),
    ]
}

/// HSL channels back to sRGB, as a browser converts `hsl()`.
pub fn hsl_to_rgb(c: Hsl, alpha: f64) -> Rgba {
    let lt = c[2] / 100.0;
    let k = (c[1] / 100.0) * lt.min(1.0 - lt);
    let hue = (if c[0] < 0.0 {
        (c[0] % 360.0) + 360.0
    } else {
        c[0]
    }) / 30.0;
    let [x, y, z] = [0.0, 8.0, 4.0].map(|o: f64| {
        let t = (o + hue) % 12.0;
        (lt - k * (-1.0f64).max((t - 3.0).min(9.0 - t).min(1.0))) * 255.0
    });
    [x, y, z, alpha]
}

/// `c` with its channels rounded to 10 decimals, as khroma writes `rgb()`.
pub fn khroma_rgb(c: Rgba) -> Rgba {
    [round10(c[0]), round10(c[1]), round10(c[2]), c[3]]
}

/// `c` with `r`, `g` and `b` added to its channels, each clamped to 0–255 (khroma's `adjust`).
pub fn adjust_channels(c: Rgba, r: f64, g: f64, b: f64) -> Rgba {
    [
        clamp(c[0] + r, 255.0),
        clamp(c[1] + g, 255.0),
        clamp(c[2] + b, 255.0),
        c[3],
    ]
}

/// The sRGB inverse.
pub fn invert_color(c: Rgba) -> Rgba {
    [255.0 - c[0], 255.0 - c[1], 255.0 - c[2], c[3]]
}

fn byte(n: f64) -> String {
    format!("{:02x}", crate::jsnum::round(clamp(n, 255.0)) as u8)
}

/// Six hex digits, or eight when not opaque.
pub fn format_color(c: Rgba) -> String {
    let mut s = format!("#{}{}{}", byte(c[0]), byte(c[1]), byte(c[2]));
    if c[3] < 1.0 {
        s += &byte(c[3] * 255.0);
    }
    s
}

fn linear(c: f64) -> f64 {
    let s = c / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// WCAG 2 relative luminance (alpha ignored).
pub fn luminance(c: Rgba) -> f64 {
    0.2126 * linear(c[0]) + 0.7152 * linear(c[1]) + 0.0722 * linear(c[2])
}

/// WCAG 2 contrast ratio, 1–21.
pub fn contrast_ratio(a: Rgba, b: Rgba) -> f64 {
    let la = luminance(a);
    let lb = luminance(b);
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// `top` painted over an opaque `bottom`.
pub fn composite(top: Rgba, bottom: Rgba) -> Rgba {
    let a = top[3];
    [
        top[0] * a + bottom[0] * (1.0 - a),
        top[1] * a + bottom[1] * (1.0 - a),
        top[2] * a + bottom[2] * (1.0 - a),
        1.0,
    ]
}
