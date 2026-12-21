// Ported from @mermaid-js/diagram-zenuml 13.0.0, `src/render/icons/{glyph,fragment,return,
// robustness}.ts`.
// Mermaid: Copyright (c) 2014 - 2022 Knut Sveidqvist. MIT License (see THIRD_PARTY_NOTICES).
//
// Adapted from https://github.com/mermaid-js/zenuml-core (MIT). Copyright (c) 2022 Peng Xiao.

//! The static icons: the fragment tabs' and the return arrow's drawings, and the robustness
//! symbols of the participants. Icon artwork from host icon packs is not drawn.

use naiad_core::svg::{Attr, PathBuilder, SvgWriter, Value, check_style};

use super::{n, s};

/// `checkedPathData`: decodes bounded path commands into numeric writer operations.
pub(crate) fn checked_path_data(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut path = PathBuilder::new();
    let mut i = 0usize;
    let (mut x, mut y, mut start_x, mut start_y, mut cx, mut cy) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut command = ' ';
    let mut last = ' ';
    let skip = |i: &mut usize| {
        while *i < chars.len() && matches!(chars[*i], ' ' | ',' | '\t' | '\r' | '\n') {
            *i += 1;
        }
    };
    let read = |i: &mut usize| -> f64 {
        skip(i);
        let begin = *i;
        if matches!(chars.get(*i), Some('+' | '-')) {
            *i += 1;
        }
        while chars.get(*i).is_some_and(char::is_ascii_digit) {
            *i += 1;
        }
        if chars.get(*i) == Some(&'.') {
            *i += 1;
            while chars.get(*i).is_some_and(char::is_ascii_digit) {
                *i += 1;
            }
        }
        if matches!(chars.get(*i), Some('e' | 'E')) {
            let mark = *i;
            *i += 1;
            if matches!(chars.get(*i), Some('+' | '-')) {
                *i += 1;
            }
            if chars.get(*i).is_some_and(char::is_ascii_digit) {
                while chars.get(*i).is_some_and(char::is_ascii_digit) {
                    *i += 1;
                }
            } else {
                *i = mark;
            }
        }
        chars[begin..*i]
            .iter()
            .collect::<String>()
            .parse()
            .unwrap_or(0.0)
    };
    let flag = |i: &mut usize| -> bool {
        skip(i);
        let bit = chars.get(*i).copied();
        *i += 1;
        bit == Some('1')
    };
    skip(&mut i);
    while i < chars.len() {
        if chars[i].is_ascii_alphabetic() {
            command = chars[i];
            i += 1;
        }
        let op = command.to_ascii_uppercase();
        let relative = op != command;
        let (mut end_x, mut end_y) = (x, y);
        match op {
            'Z' => {
                path = path.close();
                end_x = start_x;
                end_y = start_y;
                command = ' ';
            }
            'M' => {
                end_x = read(&mut i) + if relative { x } else { 0.0 };
                end_y = read(&mut i) + if relative { y } else { 0.0 };
                start_x = end_x;
                start_y = end_y;
                path = path.move_to(end_x, end_y);
                command = if relative { 'l' } else { 'L' };
            }
            'L' => {
                end_x = read(&mut i) + if relative { x } else { 0.0 };
                end_y = read(&mut i) + if relative { y } else { 0.0 };
                path = path.line_to(end_x, end_y);
            }
            'H' => {
                end_x = read(&mut i) + if relative { x } else { 0.0 };
                path = path.line_to(end_x, y);
            }
            'V' => {
                end_y = read(&mut i) + if relative { y } else { 0.0 };
                path = path.line_to(x, end_y);
            }
            'C' | 'S' | 'Q' | 'T' => {
                let cubic = op == 'C' || op == 'S';
                let explicit = op == 'C' || op == 'Q';
                let reflect = if cubic {
                    last == 'C' || last == 'S'
                } else {
                    last == 'Q' || last == 'T'
                };
                let next_x = |i: &mut usize| read(i) + if relative { x } else { 0.0 };
                let x1 = if explicit {
                    next_x(&mut i)
                } else if reflect {
                    2.0 * x - cx
                } else {
                    x
                };
                let next_y = |i: &mut usize| read(i) + if relative { y } else { 0.0 };
                let y1 = if explicit {
                    next_y(&mut i)
                } else if reflect {
                    2.0 * y - cy
                } else {
                    y
                };
                cx = if cubic { next_x(&mut i) } else { x1 };
                cy = if cubic { next_y(&mut i) } else { y1 };
                end_x = next_x(&mut i);
                end_y = next_y(&mut i);
                path = if cubic {
                    path.curve_to(x1, y1, cx, cy, end_x, end_y)
                } else {
                    path.quad_to(cx, cy, end_x, end_y)
                };
            }
            'A' => {
                let rx = read(&mut i);
                let ry = read(&mut i);
                let rotation = read(&mut i);
                let large = flag(&mut i);
                let sweep = flag(&mut i);
                end_x = read(&mut i) + if relative { x } else { 0.0 };
                end_y = read(&mut i) + if relative { y } else { 0.0 };
                path = path.arc_to(rx, ry, rotation, large, sweep, end_x, end_y);
            }
            _ => break,
        }
        x = end_x;
        y = end_y;
        last = op;
        skip(&mut i);
    }
    path.done()
}

struct FragmentIcon {
    kind: &'static str,
    view_box: [f64; 4],
    paths: &'static [&'static str],
}

const FRAGMENT_ICONS: &[FragmentIcon] = &[
    FragmentIcon {
        kind: "ref",
        view_box: [0.0, 0.0, 24.0, 24.0],
        paths: &[
            "M10 6H18C19.1046 6 20 6.89543 20 8V16C20 17.1046 19.1046 18 18 18H10",
            "M10 6L6 12L10 18",
        ],
    },
    FragmentIcon {
        kind: "alt",
        view_box: [0.0, 0.0, 24.0, 24.0],
        paths: &["M12 8L20 12L12 16L4 12L12 8Z"],
    },
    FragmentIcon {
        kind: "loop",
        view_box: [0.0, 0.0, 1024.0, 1024.0],
        paths: &[
            "M960 101.84l-896.002.002c-35.344 0-64 28.656-64 64v576c0 35.36 28.656 64 64 64h160c20.496 0 32-26.32 32-31.984v-.016c0-5.824-10.88-32.416-32-32.416h-120.96c-21.376 0-38.72-17.344-38.72-38.72V206.002c0-21.391 17.328-38.72 38.72-38.72l818.272-1.007c21.376 0 38.72 17.328 38.72 38.72V702.69c0 21.376-17.344 38.72-38.72 38.72H518.142l75.984-68.912c9.344-8.944 12.369-23.408 3.025-32.336l-5.472-8.064c-9.376-8.945-24.496-8.945-33.84 0L428.111 750.53c-.192.16-.368.224-.528.368l-8.48 8.096c-4.672 4.431-7.008 10.335-6.976 16.223-.032 5.904 2.288 11.777 6.977 16.288l8.48 8.096c.16.16.368.192.528.336L555.84 915.44c9.344 8.944 24.464 8.944 33.84 0l5.472-8.065c9.344-8.944 6.32-23.44-3.025-32.368l-77.135-69.168H960c35.343 0 64-28.64 64-64v-576c0-35.344-28.657-64-64-64z",
        ],
    },
    FragmentIcon {
        kind: "opt",
        view_box: [0.0, 0.0, 24.0, 24.0],
        paths: &[],
    },
    FragmentIcon {
        kind: "par",
        view_box: [0.0, 0.0, 24.0, 24.0],
        paths: &["M5 10H19", "M5 14H19"],
    },
    FragmentIcon {
        kind: "critical",
        view_box: [0.0, 0.0, 24.0, 24.0],
        paths: &["M12 5L19 12L12 19L5 12L12 5Z", "M12 9V13", "M12 15V15.5"],
    },
    FragmentIcon {
        kind: "try",
        view_box: [0.0, 3.0, 76.0, 76.0],
        paths: &[
            "M 26,22.0001L 27,21.9998L 27,27L 26.0001,27.0003C 23.2386,27.0003 21.0001,29.2389 21.0001,32.0003L 21,46.0002C 21,48.7616 23.2386,51.0002 25.9999,51.0002L 27,51.0002L 27,47L 33.75,53.5L 27,60L 27,56L 26,56C 20.4771,56 16,51.5229 16,46L 16,32.0001C 16,26.4773 20.4771,22.0001 26,22.0001 Z M 33,27L 59,27L 59,32L 33,32L 33,27 Z M 36,35L 59,35L 59,40L 36,40L 36,35 Z M 33,43L 59,43L 59,48L 33,48L 33,43 Z",
        ],
    },
    FragmentIcon {
        kind: "section",
        view_box: [0.0, 0.0, 15.0, 15.0],
        paths: &[
            "M2 1.5C2 1.77614 1.77614 2 1.5 2C1.22386 2 1 1.77614 1 1.5C1 1.22386 1.22386 1 1.5 1C1.77614 1 2 1.22386 2 1.5ZM2 5L2 10H13V5H2ZM2 4C1.44772 4 1 4.44772 1 5V10C1 10.5523 1.44772 11 2 11H13C13.5523 11 14 10.5523 14 10V5C14 4.44772 13.5523 4 13 4H2ZM1.5 14C1.77614 14 2 13.7761 2 13.5C2 13.2239 1.77614 13 1.5 13C1.22386 13 1 13.2239 1 13.5C1 13.7761 1.22386 14 1.5 14ZM4 1.5C4 1.77614 3.77614 2 3.5 2C3.22386 2 3 1.77614 3 1.5C3 1.22386 3.22386 1 3.5 1C3.77614 1 4 1.22386 4 1.5ZM3.5 14C3.77614 14 4 13.7761 4 13.5C4 13.2239 3.77614 13 3.5 13C3.22386 13 3 13.2239 3 13.5C3 13.7761 3.22386 14 3.5 14ZM6 1.5C6 1.77614 5.77614 2 5.5 2C5.22386 2 5 1.77614 5 1.5C5 1.22386 5.22386 1 5.5 1C5.77614 1 6 1.22386 6 1.5ZM5.5 14C5.77614 14 6 13.7761 6 13.5C6 13.2239 5.77614 13 5.5 13C5.22386 13 5 13.2239 5 13.5C5 13.7761 5.22386 14 5.5 14ZM8 1.5C8 1.77614 7.77614 2 7.5 2C7.22386 2 7 1.77614 7 1.5C7 1.22386 7.22386 1 7.5 1C7.77614 1 8 1.22386 8 1.5ZM7.5 14C7.77614 14 8 13.7761 8 13.5C8 13.2239 7.77614 13 7.5 13C7.22386 13 7 13.2239 7 13.5C7 13.7761 7.22386 14 7.5 14ZM10 1.5C10 1.77614 9.77614 2 9.5 2C9.22386 2 9 1.77614 9 1.5C9 1.22386 9.22386 1 9.5 1C9.77614 1 10 1.22386 10 1.5ZM9.5 14C9.77614 14 10 13.7761 10 13.5C10 13.2239 9.77614 13 9.5 13C9.22386 13 9 13.2239 9 13.5C9 13.7761 9.22386 14 9.5 14ZM12 1.5C12 1.77614 11.7761 2 11.5 2C11.2239 2 11 1.77614 11 1.5C11 1.22386 11.2239 1 11.5 1C11.7761 1 12 1.22386 12 1.5ZM11.5 14C11.7761 14 12 13.7761 12 13.5C12 13.2239 11.7761 13 11.5 13C11.2239 13 11 13.2239 11 13.5C11 13.7761 11.2239 14 11.5 14ZM14 1.5C14 1.77614 13.7761 2 13.5 2C13.2239 2 13 1.77614 13 1.5C13 1.22386 13.2239 1 13.5 1C13.7761 1 14 1.22386 14 1.5ZM13.5 14C13.7761 14 14 13.7761 14 13.5C14 13.2239 13.7761 13 13.5 13C13.2239 13 13 13.2239 13 13.5C13 13.7761 13.2239 14 13.5 14Z",
        ],
    },
];

/// `drawFragmentIcon`.
pub(crate) fn draw_fragment_icon(w: &mut SvgWriter, kind: &str, x: f64, y: f64, color: &str) {
    let Some(icon) = FRAGMENT_ICONS.iter().find(|i| i.kind == kind) else {
        return;
    };
    let filled = matches!(kind, "loop" | "try" | "section");
    w.open(
        "svg",
        &[
            ("class", s("zenuml-fragment-icon")),
            ("x", n(x)),
            ("y", n(y)),
            ("width", n(20.0)),
            ("height", n(24.0)),
            ("viewBox", Some(Value::Nums(icon.view_box.to_vec()))),
            ("fill", s(if filled { color } else { "none" })),
        ],
    );
    for d in icon.paths {
        let round = matches!(kind, "alt" | "par" | "critical" | "ref");
        let section = kind == "section";
        w.leaf(
            "path",
            &[
                ("d", s(&checked_path_data(d))),
                ("stroke", s(if filled { "none" } else { color })),
                ("stroke-width", if filled { None } else { n(1.5) }),
                ("stroke-linecap", if filled { None } else { s("round") }),
                ("stroke-linejoin", if round { s("round") } else { None }),
                ("fill-rule", if section { s("evenodd") } else { None }),
                ("clip-rule", if section { s("evenodd") } else { None }),
            ],
        );
    }
    if kind == "opt" {
        let mut warnings = Vec::new();
        let dash = check_style(&["stroke-dasharray:3 2".to_owned()], &mut warnings);
        w.leaf(
            "circle",
            &[
                ("cx", n(12.0)),
                ("cy", n(12.0)),
                ("r", n(7.0)),
                ("stroke", s(color)),
                ("stroke-width", n(1.5)),
                (
                    "stroke-dasharray",
                    dash.shape.str("stroke-dasharray").and_then(s),
                ),
                ("stroke-linecap", s("round")),
            ],
        );
    }
    w.close();
}

const RETURN_PATHS: [&str; 2] = [
    "M256 0C114.84 0 0 114.84 0 256s114.84 256 256 256 256-114.84 256-256S397.16 0 256 0Zm0 469.33c-117.63 0-213.33-95.7-213.33-213.33S138.37 42.67 256 42.67 469.33 138.37 469.33 256 373.63 469.33 256 469.33Z",
    "M288 192h-87.16l27.58-27.58a21.33 21.33 0 1 0-30.17-30.17l-64 64a21.33 21.33 0 0 0 0 30.17l64 64a21.33 21.33 0 0 0 30.17-30.17l-27.58-27.58H288a53.33 53.33 0 0 1 0 106.67h-32a21.33 21.33 0 0 0 0 42.66h32a96 96 0 0 0 0-192Z",
];

/// `drawReturnIcon`.
pub(crate) fn draw_return_icon(
    w: &mut SvgWriter,
    icon_x: f64,
    icon_y: f64,
    icon_size: f64,
    color: &str,
    filter: Option<String>,
) {
    w.open(
        "svg",
        &[
            ("x", n(icon_x)),
            ("y", n(icon_y)),
            ("width", n(icon_size)),
            ("height", n(icon_size)),
            ("viewBox", Some(Value::Nums(vec![0.0, 0.0, 512.0, 512.0]))),
            ("filter", filter.map(Value::Str)),
        ],
    );
    for data in RETURN_PATHS {
        let attrs: [Attr; 3] = [
            ("d", s(&checked_path_data(data))),
            ("class", s("return-icon")),
            ("fill", s(color)),
        ];
        w.leaf("path", &attrs);
    }
    w.close();
}

struct RobustnessIcon {
    kind: &'static str,
    view_box: [f64; 4],
    stroke_width: f64,
    paths: &'static [&'static str],
}

const ROBUSTNESS_ICONS: &[RobustnessIcon] = &[
    RobustnessIcon {
        kind: "boundary",
        view_box: [0.0, 0.0, 101.0, 78.0],
        stroke_width: 4.2083,
        paths: &[
            "M96.3563 39.4479C96.3563 48.4904 92.6755 57.1625 86.1237 63.5566C79.5718 69.9506 70.6856 73.5427 61.4199 73.5427C52.1541 73.5427 43.2679 69.9506 36.7161 63.5566C30.1642 57.1625 26.4834 48.4904 26.4834 39.4479C26.4834 30.147 30.1642 21.2271 36.7161 14.6504C43.2679 8.07366 52.1541 4.37891 61.4199 4.37891C70.6856 4.37891 79.5718 8.07366 86.1237 14.6504C92.6755 21.2271 96.3563 30.147 96.3563 39.4479V39.4479Z",
            "M27.3611 39.4482H3.93945",
            "M4.91504 4.37891V74.5168",
        ],
    },
    RobustnessIcon {
        kind: "control",
        view_box: [0.0, 0.0, 77.0, 86.0],
        stroke_width: 3.5833,
        paths: &[
            "M74.0149 46.8888C74.0149 51.5755 73.0918 56.2163 71.2983 60.5463C69.5048 64.8762 66.876 68.8105 63.562 72.1245C60.248 75.4385 56.3137 78.0673 51.9838 79.8608C47.6538 81.6543 43.013 82.5774 38.3263 82.5774C33.6396 82.5774 28.9988 81.6543 24.6689 79.8608C20.3389 78.0673 16.4046 75.4385 13.0907 72.1245C9.77666 68.8105 7.14785 64.8762 5.35433 60.5463C3.56081 56.2163 2.6377 51.5755 2.6377 46.8888C2.6377 42.2021 3.56081 37.5613 5.35433 33.2314C7.14785 28.9014 9.77666 24.9671 13.0907 21.6532C16.4046 18.3392 20.3389 15.7104 24.6689 13.9168C28.9988 12.1233 33.6396 11.2002 38.3263 11.2002C43.013 11.2002 47.6538 12.1233 51.9838 13.9168C56.3137 15.7104 60.248 18.3392 63.562 21.6532C66.876 24.9671 69.5048 28.9014 71.2983 33.2314C73.0918 37.5613 74.0149 42.2021 74.0149 46.8888V46.8888Z",
            "M47.5352 2.30371L37.5352 11.5001L47.5352 20.6966",
        ],
    },
    RobustnessIcon {
        kind: "entity",
        view_box: [0.0, 0.0, 77.0, 80.0],
        stroke_width: 3.3333,
        paths: &[
            "M74.0149 38.8888C74.0149 43.5755 73.0918 48.2163 71.2983 52.5463C69.5048 56.8762 66.876 60.8105 63.562 64.1245C60.248 67.4385 56.3137 70.0673 51.9838 71.8608C47.6538 73.6543 43.013 74.5774 38.3263 74.5774C33.6396 74.5774 28.9988 73.6543 24.6689 71.8608C20.3389 70.0673 16.4046 67.4385 13.0907 64.1245C9.77666 60.8105 7.14785 56.8762 5.35433 52.5463C3.56081 48.2163 2.6377 43.5755 2.6377 38.8888C2.6377 34.2021 3.56081 29.5613 5.35433 25.2314C7.14785 20.9014 9.77666 16.9671 13.0907 13.6532C16.4046 10.3392 20.3389 7.71035 24.6689 5.91683C28.9988 4.12331 33.6396 3.2002 38.3263 3.2002C43.013 3.2002 47.6538 4.12331 51.9838 5.91683C56.3137 7.71035 60.248 10.3392 63.562 13.6532C66.876 16.9671 69.5048 20.9014 71.2983 25.2314C73.0918 29.5613 74.0149 34.2021 74.0149 38.8888V38.8888Z",
            "M2.69922 75.4727L75.6992 75.5154",
        ],
    },
];

/// `drawCoreRobustnessIcon`.
pub(crate) fn draw_core_robustness_icon(w: &mut SvgWriter, kind: &str, color: &str) {
    let Some(icon) = ROBUSTNESS_ICONS.iter().find(|i| i.kind == kind) else {
        return;
    };
    w.open(
        "svg",
        &[
            ("viewBox", Some(Value::Nums(icon.view_box.to_vec()))),
            ("width", n(24.0)),
            ("height", n(24.0)),
            ("fill", s("none")),
            ("color", s(color)),
        ],
    );
    for d in icon.paths {
        w.leaf(
            "path",
            &[
                ("d", s(&checked_path_data(d))),
                ("stroke", s("currentColor")),
                ("stroke-width", n(icon.stroke_width)),
            ],
        );
    }
    w.close();
}
