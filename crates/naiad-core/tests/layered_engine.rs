//! Checks the layered engine against upstream bit for bit, on the random graphs in
//! `conformance/engine/layered.json` (regenerate with `node conformance/tools/engine.mjs`).

use naiad_core::layout::layered::{
    Groups, Kind, LEdge, LNode, LayeredOptions, layered, ledge, lnode,
};
use serde_json::Value;

fn num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().expect("a number"),
        Value::String(s) => match s.as_str() {
            "NaN" => f64::NAN,
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            other => panic!("not a number: {other}"),
        },
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Null => f64::NAN,
        other => panic!("not a number: {other}"),
    }
}

fn same(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

fn kind(k: f64) -> Kind {
    match k as u8 {
        0 => Kind::Node,
        1 => Kind::Dummy,
        2 => Kind::Label,
        3 => Kind::StartPort,
        _ => Kind::EndPort,
    }
}

fn run(case: &Value) -> Vec<String> {
    let mut nodes: Vec<LNode> = case["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            let mut node = lnode(num(&n["w"]), num(&n["h"]), kind(num(&n["kind"])));
            node.pin = num(&n["pin"]);
            node.hint = num(&n["hint"]);
            node.key = num(&n["key"]);
            node.span = num(&n["span"]);
            node.bias = num(&n["bias"]);
            node
        })
        .collect();
    let mut edges: Vec<LEdge> = case["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            let mut edge = ledge(
                num(&e["tail"]) as usize,
                num(&e["head"]) as usize,
                num(&e["minlen"]),
                num(&e["labelW"]),
                num(&e["labelH"]),
            );
            edge.tail_dx = num(&e["tailDx"]);
            edge.head_dx = num(&e["headDx"]);
            edge.tail_fixed = e["tailFixed"].as_bool().unwrap();
            edge.head_fixed = e["headFixed"].as_bool().unwrap();
            edge.tail_end = num(&e["tailEnd"]);
            edge.head_end = num(&e["headEnd"]);
            edge.heads = e["heads"].as_u64().map_or(1, |h| h as u8);
            edge.port = e["port"].as_bool().unwrap_or(false);
            edge
        })
        .collect();
    let o = &case["opt"];
    let flag = |k: &str| o[k].as_bool().unwrap_or(false);
    let ints = |v: &Value| {
        v.as_array()
            .unwrap()
            .iter()
            .map(|x| num(x) as i32)
            .collect()
    };
    let opt = LayeredOptions {
        node_sep: num(&o["nodeSep"]),
        edge_sep: num(&o["edgeSep"]),
        rank_sep: num(&o["rankSep"]),
        port_sep: num(&o["portSep"]),
        tracks: flag("tracks"),
        straight: flag("straight"),
        apart: flag("apart"),
        head_room: o.get("headRoom").map(num),
        groups: o.get("groups").filter(|g| !g.is_null()).map(|g| Groups {
            of: ints(&g["of"]),
            parent: ints(&g["parent"]),
        }),
        order_only: flag("orderOnly"),
        metrics: None,
        grid: o.get("grid").map(num),
    };
    let result = layered(&mut nodes, &mut edges, &opt);
    let mut why = Vec::new();
    let r = &case["result"];
    if !same(result.width, num(&r["width"])) || !same(result.height, num(&r["height"])) {
        why.push(format!(
            "size {}x{} vs {}x{}",
            result.width, result.height, r["width"], r["height"]
        ));
    }
    if let Some(cr) = r.get("crossings")
        && (result.crossings != Some(num(cr) as usize)
            || result.declared != Some(num(&r["declared"]) as usize))
    {
        why.push(format!(
            "crossings {:?}/{:?} vs {cr}/{}",
            result.crossings, result.declared, r["declared"]
        ));
    }
    let out = &case["out"];
    for (i, n) in out["nodes"].as_array().unwrap().iter().enumerate() {
        let node = &nodes[i];
        if !same(node.x, num(&n[0])) || !same(node.y, num(&n[1])) || node.rank != num(&n[2]) as i32
        {
            why.push(format!(
                "node {i}: ({}, {}, {}) vs {n}",
                node.x, node.y, node.rank
            ));
        }
    }
    for (i, e) in out["edges"].as_array().unwrap().iter().enumerate() {
        let edge = &edges[i];
        let pts: Vec<f64> = e["points"].as_array().unwrap().iter().map(num).collect();
        let pts_same = pts.len() == edge.points.len()
            && pts.iter().zip(&edge.points).all(|(a, b)| same(*a, *b));
        if edge.reversed != e["reversed"].as_bool().unwrap() || !pts_same {
            why.push(format!(
                "edge {i}: {:?} {:?} vs {e}",
                edge.reversed, edge.points
            ));
        } else if !same(edge.label_x, num(&e["label"][0]))
            || !same(edge.label_y, num(&e["label"][1]))
            || !same(edge.tail_dx, num(&e["dx"][0]))
            || !same(edge.head_dx, num(&e["dx"][1]))
        {
            why.push(format!(
                "edge {i} label/dx: ({}, {}) ({}, {}) vs {e}",
                edge.label_x, edge.label_y, edge.tail_dx, edge.head_dx
            ));
        }
    }
    why
}

#[test]
fn matches_upstream() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../conformance/engine/layered.json"
    );
    let cases: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(path).expect("fixture")).expect("json");
    let only: Option<usize> = std::env::var("NAIAD_CASE")
        .ok()
        .and_then(|s| s.parse().ok());
    let mut failures = Vec::new();
    for (c, case) in cases.iter().enumerate() {
        if only.is_some_and(|o| o != c) {
            continue;
        }
        let why = run(case);
        if !why.is_empty() {
            failures.push(format!(
                "case {c} ({}): {}",
                case["variant"],
                why[..why.len().min(3)].join("; ")
            ));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures[..failures.len().min(15)].join("\n")
    );
}
