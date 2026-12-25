//! Every `point` and v1 ink line the brain accepts must parse here to the same
//! numbers and label: the brain stops the whole task when the client refuses a
//! `point`. The cases are the brain parser's own, recorded for the Rust brain
//! (clients/brain/lines/tests/fixtures/lines_cases.json; a Python test keeps
//! them in step with src/freefall/commands.py).

use std::path::Path;

use freefall_client_core::lines::{Line, ShowLine, parse};
use serde_json::Value;

#[test]
fn show_lines_the_brain_accepts_parse_the_same_here() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../brain/lines/tests/fixtures/lines_cases.json");
    let cases: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (mut points, mut elements, mut ink) = (0, 0, 0);
    let mut bad = Vec::new();
    for case in cases["lines"].as_array().unwrap() {
        let out = &case["o"];
        if out["rejected"] == true {
            continue;
        }
        let (Some(verb), Some(raw)) = (out["verb"].as_str(), out["raw"].as_str()) else {
            continue;
        };
        let int = |name: &str| out["args"][name].as_i64();
        // Shapes with options (`color=`, `@id`, `#N`) go only to clients with `draw`.
        let v1 = |count| {
            raw.split(' ').skip(1).filter(|t| t.parse::<i64>().is_ok()).count() == count
                && raw.split(' ').count() == count + 1
        };
        let same = match verb {
            "point_at" => {
                points += 1;
                matches!(parse(raw), Ok(Line::Show(ShowLine::Point { x, y, label }))
                    if Some(x) == int("x") && Some(y) == int("y") && Some(label.as_str()) == out["args"]["label"].as_str())
            }
            "el_point" => {
                elements += 1;
                // Without a label the brain fills in the element's own name for itself.
                matches!(parse(raw), Ok(Line::Show(ShowLine::PointElement { n, label }))
                    if Some(n as i64) == int("el") && (label.is_empty() != raw.contains('"'))
                        && (label.is_empty() || Some(label.as_str()) == out["args"]["label"].as_str()))
            }
            "circle" if v1(3) => {
                ink += 1;
                matches!(parse(raw), Ok(Line::Show(ShowLine::Circle { x, y, r }))
                    if Some(x) == int("x") && Some(y) == int("y") && Some(r) == int("r"))
            }
            "arrow" if v1(4) => {
                ink += 1;
                matches!(parse(raw), Ok(Line::Show(ShowLine::Arrow { x1, y1, x2, y2 }))
                    if Some(x1) == int("x1") && Some(y1) == int("y1") && Some(x2) == int("x2") && Some(y2) == int("y2"))
            }
            "highlight" if v1(4) => {
                ink += 1;
                matches!(parse(raw), Ok(Line::Show(ShowLine::Highlight { x, y, w, h }))
                    if Some(x) == int("x") && Some(y) == int("y") && Some(w) == int("w") && Some(h) == int("h"))
            }
            "clear" => {
                ink += 1;
                parse(raw) == Ok(Line::Show(ShowLine::Clear))
            }
            _ => continue,
        };
        if !same {
            bad.push(format!("{raw:?} -> {:?}, the brain: {}", parse(raw), out["args"]));
        }
    }
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad.join("\n"));
    assert!(
        points > 200 && elements > 40 && ink > 60,
        "the cases are there: {points} {elements} {ink}"
    );
}
