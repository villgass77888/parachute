//! Every draw line the brain sends must be read here to the same drawing. The
//! cases are the brain parser's own, as in `show_lines_parity.rs`.

use std::path::Path;

use freefall_client_core::draw::text::asks_for_secret;
use freefall_client_core::draw::{DrawLine, Drawing, Place, Shape, parse};
use serde_json::{Value, json};

fn cases() -> Vec<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../brain/lines/tests/fixtures/lines_cases.json");
    let cases: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    cases["lines"].as_array().unwrap().clone()
}

fn verb(shape: Shape) -> String {
    match shape {
        Shape::Step(_) => "step".into(),
        shape => format!("{shape:?}").to_lowercase(),
    }
}

/// `d` in the words of the brain's parser.
fn args(d: &Drawing) -> (String, Value) {
    let mut a = json!({});
    let verb = match &d.place {
        Place::Element(n) => {
            a["el"] = json!(n);
            format!("el_{}", verb(d.shape))
        }
        _ => verb(d.shape),
    };
    match (&d.place, d.shape) {
        (Place::At((x, y)), _) => (a["x"], a["y"]) = (json!(x), json!(y)),
        (Place::Circle((x, y), r), _) => (a["x"], a["y"], a["r"]) = (json!(x), json!(y), json!(r)),
        (Place::Area([x, y, w, h]), _) => {
            (a["x"], a["y"]) = (json!(x), json!(y));
            (a["w"], a["h"]) = (json!(w), json!(h));
        }
        (Place::Path(p), Shape::Line | Shape::Arrow) => {
            (a["x1"], a["y1"]) = (json!(p[0].0), json!(p[0].1));
            (a["x2"], a["y2"]) = (json!(p[1].0), json!(p[1].1));
        }
        (Place::Path(p), Shape::Stroke) => a["pts"] = json!(p),
        (Place::Path(p), _) => {
            (a["x"], a["y"]) = (json!(p[0].0), json!(p[0].1));
            let moves = p.windows(2).map(|w| (w[1].0 - w[0].0, w[1].1 - w[0].1));
            a["moves"] = json!(moves.collect::<Vec<_>>());
        }
        (Place::Element(_) | Place::Anywhere, _) => {}
    }
    if let Shape::Step(k) = d.shape {
        a["n"] = json!(k);
    }
    let words = matches!(d.shape, Shape::Label | Shape::Card | Shape::Text | Shape::Answer);
    for (key, value) in [
        (if words { "text" } else { "label" }, d.text.as_ref().map(|t| json!(t))),
        ("id", d.id.as_ref().map(|t| json!(t))),
        ("icon", d.icon.as_ref().map(|t| json!(t))),
        ("width", d.width.map(|n| json!(n))),
        ("speed", d.speed.map(|n| json!(n))),
        ("straight", d.straight.then_some(json!(true))),
        ("keep", d.keep.then_some(json!(true))),
    ] {
        if let Some(value) = value {
            a[key] = value;
        }
    }
    (verb, a)
}

/// The colour the brain names; None without one.
fn color(name: Option<&str>) -> Option<[u8; 4]> {
    let line = format!("line 0 0 1 1 color={}", name?);
    match parse(&line, (9, 9)) {
        Ok(DrawLine::Draw(d)) => d.color,
        other => panic!("{line}: {other:?}"),
    }
}

#[test]
fn draw_lines_the_brain_sends_are_read_the_same_here() {
    let mut seen = std::collections::BTreeMap::<String, usize>::new();
    let mut bad = Vec::new();
    for case in cases() {
        let out = &case["o"];
        let (Some(name), Some(raw)) = (out["verb"].as_str(), out["raw"].as_str()) else {
            continue;
        };
        let shape = name.strip_prefix("el_").unwrap_or(name);
        let shapes =
            "box highlight circle ellipse line arrow stroke step label card text pen marker answer erase clear";
        // Without a frame the brain sends nothing for one.
        let (true, Some(w), Some(h)) = (
            shapes.split(' ').any(|s| s == shape),
            case["w"].as_i64(),
            case["h"].as_i64(),
        ) else {
            continue;
        };
        *seen.entry(name.into()).or_default() += 1;
        let mut theirs = out["args"].clone();
        let here = parse(raw, (w, h));
        let same = match &here {
            Ok(DrawLine::Draw(d)) => {
                let theirs = theirs.as_object_mut().unwrap();
                let hue = theirs.remove("color");
                theirs.remove("element");
                theirs.remove("table");
                // An empty label is no label.
                theirs.retain(|_, v| v != "");
                args(d) == (name.to_string(), json!(theirs)) && d.color == color(hue.as_ref().and_then(Value::as_str))
            }
            Ok(DrawLine::Erase(id)) => name == "erase" && theirs == json!({ "id": id }),
            Ok(DrawLine::EraseArea([x, y, w, h])) => {
                name == "erase" && theirs == json!({"x": x, "y": y, "w": w, "h": h})
            }
            Ok(DrawLine::Clear) => name == "clear",
            // Stricter here: the brain lets a tab inside "the verification code" pass.
            Err(why) => why.contains("password or code") && theirs["text"].as_str().is_some_and(|t| t.contains('\t')),
        };
        if !same {
            bad.push(format!("{raw:?} -> {here:?}, the brain: {}", out["args"]));
        }
    }
    println!("{seen:?}");
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad.join("\n"));
    assert!(seen.len() == 18 && seen.values().all(|n| *n >= 10), "{seen:?}");
}

#[test]
fn what_the_brain_refuses_is_not_drawn_here() {
    let mut secrets = 0;
    let mut drawn = Vec::new();
    for case in cases() {
        let (out, line) = (&case["o"], case["l"].as_str().unwrap());
        let Some(why) = out["reason"].as_str().filter(|_| out["rejected"] == true) else {
            continue;
        };
        if why.contains("asks for a password or code") {
            secrets += 1;
            assert!(asks_for_secret(line), "{line}");
        }
        let (Some(w), Some(h)) = (case["w"].as_i64(), case["h"].as_i64()) else {
            continue;
        };
        // An element is looked up when it is drawn, not when it is read.
        if !why.contains("element") && parse(line, (w, h)).is_ok() {
            drawn.push(format!("{line:?}: {why}"));
        }
    }
    assert!(drawn.is_empty(), "{} are drawn:\n{}", drawn.len(), drawn.join("\n"));
    assert!(secrets > 80, "{secrets}");
}
