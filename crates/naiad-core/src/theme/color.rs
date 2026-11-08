// Ported from @mermaid-js/core 13.0.0-alpha.1, `src/theme/color.ts` and `src/theme/named.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).

//! Colour maths: parsing CSS colours and WCAG contrast.
//!
//! Not ported yet: mixing and the HSL steps the theme engine derives colours with.

/// A colour's channels: red, green and blue in 0–255, and alpha in 0–1.
pub type Rgba = [f64; 4];

/// CSS named colours (CSS Color 4), packed as `name` + six hex digits.
const NAMED: &str = "alicebluef0f8ff antiquewhitefaebd7 aqua00ffff aquamarine7fffd4 azuref0ffff beigef5f5dc bisqueffe4c4 black000000 blanchedalmondffebcd blue0000ff blueviolet8a2be2 browna52a2a burlywooddeb887 cadetblue5f9ea0 chartreuse7fff00 chocolated2691e coralff7f50 cornflowerblue6495ed cornsilkfff8dc crimsondc143c cyan00ffff darkblue00008b darkcyan008b8b darkgoldenrodb8860b darkgraya9a9a9 darkgreen006400 darkkhakibdb76b darkmagenta8b008b darkolivegreen556b2f darkorangeff8c00 darkorchid9932cc darkred8b0000 darksalmone9967a darkseagreen8fbc8f darkslateblue483d8b darkslategray2f4f4f darkturquoise00ced1 darkviolet9400d3 deeppinkff1493 deepskyblue00bfff dimgray696969 dodgerblue1e90ff firebrickb22222 floralwhitefffaf0 forestgreen228b22 fuchsiaff00ff gainsborodcdcdc ghostwhitef8f8ff goldffd700 goldenroddaa520 gray808080 green008000 greenyellowadff2f honeydewf0fff0 hotpinkff69b4 indianredcd5c5c indigo4b0082 ivoryfffff0 khakif0e68c lavendere6e6fa lavenderblushfff0f5 lawngreen7cfc00 lemonchiffonfffacd lightblueadd8e6 lightcoralf08080 lightcyane0ffff lightgoldenrodyellowfafad2 lightgrayd3d3d3 lightgreen90ee90 lightpinkffb6c1 lightsalmonffa07a lightseagreen20b2aa lightskyblue87cefa lightslategray778899 lightsteelblueb0c4de lightyellowffffe0 lime00ff00 limegreen32cd32 linenfaf0e6 magentaff00ff maroon800000 mediumaquamarine66cdaa mediumblue0000cd mediumorchidba55d3 mediumpurple9370db mediumseagreen3cb371 mediumslateblue7b68ee mediumspringgreen00fa9a mediumturquoise48d1cc mediumvioletredc71585 midnightblue191970 mintcreamf5fffa mistyroseffe4e1 moccasinffe4b5 navajowhiteffdead navy000080 oldlacefdf5e6 olive808000 olivedrab6b8e23 orangeffa500 orangeredff4500 orchidda70d6 palegoldenrodeee8aa palegreen98fb98 paleturquoiseafeeee palevioletreddb7093 papayawhipffefd5 peachpuffffdab9 perucd853f pinkffc0cb plumdda0dd powderblueb0e0e6 purple800080 rebeccapurple663399 redff0000 rosybrownbc8f8f royalblue4169e1 saddlebrown8b4513 salmonfa8072 sandybrownf4a460 seagreen2e8b57 seashellfff5ee siennaa0522d silverc0c0c0 skyblue87ceeb slateblue6a5acd slategray708090 snowfffafa springgreen00ff7f tand2b48c teal008080 thistled8bfd8 turquoise40e0d0 violetee82ee wheatf5deb3 whiteffffff whitesmokef5f5f5 yellowffff00 yellowgreen9acd32";

fn named_hex(name: &str) -> Option<&'static str> {
    let name = name.replace("grey", "gray");
    NAMED.split(' ').find_map(|e| {
        let (n, h) = e.split_at(e.len() - 6);
        (n == name).then_some(h)
    })
}

fn hex(digits: &str) -> Rgba {
    let d: String = if digits.len() < 6 {
        digits.chars().flat_map(|c| [c, c]).collect()
    } else {
        digits.to_owned()
    };
    let at = |i: usize| f64::from(u8::from_str_radix(&d[2 * i..2 * i + 2], 16).unwrap_or(0));
    [
        at(0),
        at(1),
        at(2),
        if d.len() == 8 { at(3) / 255.0 } else { 1.0 },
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

fn clamp(n: f64, max: f64) -> f64 {
    n.max(0.0).min(max)
}

/// A colour's channels, or `None` for anything only CSS can compute.
pub fn parse_color(value: &str) -> Option<Rgba> {
    let v = crate::preprocess::js_trim(value).to_lowercase();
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
