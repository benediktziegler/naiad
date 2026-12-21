//! The engine against upstream's: `conformance/theme/engine.json`, written by
//! `conformance/tools/theme.mjs` from what upstream's `createTheme` resolves.

use serde_json::Value;

use super::*;

fn read(t: &Theme, name: &str) {
    match t.defs.get(t.defs.of(name)).kind {
        Kind::Color => drop(t.color(name)),
        Kind::Length => drop(t.length(name)),
        Kind::Font => drop(t.font_named(name)),
        Kind::Filter => drop(t.filter(name)),
        _ => {}
    }
}

fn joined(entries: &Value) -> String {
    entries
        .as_array()
        .unwrap()
        .iter()
        .map(|e| format!("{}:{}", e[0].as_str().unwrap(), e[1].as_str().unwrap()))
        .collect::<Vec<_>>()
        .join(";")
}

fn rgba(v: &Value) -> Option<Rgba> {
    v.as_array().map(|a| {
        let c: Vec<f64> = a.iter().map(|x| x.as_f64().unwrap()).collect();
        [c[0], c[1], c[2], c[3]]
    })
}

fn decls_text(d: &[(String, String)]) -> String {
    d.iter()
        .map(|(p, v)| format!("{p}:{v}"))
        .collect::<Vec<_>>()
        .join(";")
}

#[test]
fn matches_upstream_engine() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/theme/engine.json"
    );
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut failures = Vec::new();
    for (n, case) in cases.iter().enumerate() {
        let config = ThemeConfig {
            theme: case["theme"].as_str().map(str::to_owned),
            variables: case["themeVariables"].as_object().cloned(),
            ..ThemeConfig::default()
        };
        let at = format!(
            "case {n} ({} {} {})",
            case["diagram"], case["theme"], case["themeVariables"]
        );
        let mut warnings = Vec::new();
        let table: Vec<&'static DiagramTable> = case["diagram"]
            .as_str()
            .map(|d| vec![tables::by_name(d).unwrap_or_else(|| panic!("no table {d}"))])
            .unwrap_or_default();
        let t = Theme::with_tables(&config, &table, "naiad", &mut warnings);
        let mut check = |what: &str, ok: bool, detail: String| {
            if !ok {
                failures.push(format!("{at}: {what}: {detail}"));
            }
        };
        let got: Vec<(String, String)> = warnings
            .iter()
            .map(|w| (w.code.clone(), w.message.clone()))
            .collect();
        let want: Vec<(String, String)> = case["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| {
                (
                    w["code"].as_str().unwrap().to_owned(),
                    w["message"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        check("warnings", got == want, format!("{got:?} != {want:?}"));
        check("dark", Value::Bool(t.dark()) == case["dark"], String::new());
        for (name, v) in case["values"].as_object().unwrap() {
            read(&t, name);
            let lit = t.value(name);
            check(
                name,
                lit == v[0].as_str().unwrap(),
                format!("{lit} != {}", v[0]),
            );
            let c = t.rgba(name);
            check(name, c == rgba(&v[1]), format!("{c:?} != {}", v[1]));
        }
        let style = t.root_style_text();
        let want = joined(&case["rootStyle"]);
        check("rootStyle", style == want, format!("\n{style}\n{want}"));
        let auto = t.auto_declarations();
        match (&auto, case["auto"].as_array()) {
            (Some((l, d)), Some(w)) => {
                check("auto light", decls_text(l) == joined(&w[0]), decls_text(l));
                check("auto dark", decls_text(d) == joined(&w[1]), decls_text(d));
            }
            (None, None) => {}
            _ => check("auto", false, format!("{auto:?}")),
        }
        for (p, v) in case["palettes"].as_object().unwrap() {
            let list = t.palette(p);
            let want: Vec<&str> = v[0]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_str().unwrap())
                .collect();
            check(p, list == want, format!("{list:?} != {want:?}"));
            let got = t.palette_rgba(p);
            let want: Vec<Option<Rgba>> = v[1].as_array().unwrap().iter().map(rgba).collect();
            check(p, got == want, format!("{got:?} != {want:?}"));
        }
        let g = t.gradient_def().map(|g| vec![g.id, g.start, g.stop]);
        let want = case["gradient"].as_array().map(|a| {
            a.iter()
                .map(|x| x.as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        });
        check("gradient", g == want, format!("{g:?} != {want:?}"));
        let o = t.outline("nodeBorder");
        check("outline", o == case["outline"].as_str().unwrap(), o.clone());
        let inks: Vec<Option<&str>> = [
            "#f9f",
            "#000",
            "navy",
            "rgba(0,0,0,0.2)",
            "yellow",
            "hsl(0 0% 40%)",
            "oklch(1 0 0)",
        ]
        .iter()
        .map(|c| t.ink(c))
        .collect();
        let want: Vec<Option<&str>> = case["inks"]
            .as_array()
            .unwrap()
            .iter()
            .map(Value::as_str)
            .collect();
        check("inks", inks == want, format!("{inks:?} != {want:?}"));
        for p in case["paddings"].as_array().unwrap() {
            let name = p[0].as_str().unwrap();
            let got = t.padding(name, 8.0);
            let want = p[1].as_f64().unwrap();
            check(name, got == want, format!("{got} != {want}"));
        }
        let u = Theme::with_tables(&config, &table, "naiad", &mut Vec::new());
        for name in case["some"].as_array().unwrap() {
            read(&u, name.as_str().unwrap());
        }
        let s = u.root_style_text();
        check(
            "someStyle",
            s == case["someStyle"].as_str().unwrap(),
            s.clone(),
        );
    }
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures
            .iter()
            .take(30)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
