//! Where everything is on the pages of [`crate::first_run`], pure. The words
//! are those of its [`View`], in the same order; nothing is left out.
//!
//! Who receives data is never below a fold: a page gets smaller measures,
//! then the companies side by side, but it does not scroll.

use crate::first_run::{Block, Page as Step, View};
use crate::glass::{self, Icon};
use crate::layout::{self, Flow, Font, Ink, Kind, Measure, PLAIN, Page, Tone};
use crate::theme::Style;

pub const MAIN: i32 = 100;
pub const BACK: i32 = 101;
pub const LEAVE: i32 = 102;

pub const WIDTH: i32 = 480;
/// The top of the window, to move it by.
pub const HEADER: i32 = 56;
/// Lines in the middle are not longer.
const LEAD: i32 = 380;

/// The page `step` for a screen that is `work` high without the taskbar.
/// `first_time`: all four pages come, and dashes say which one this is.
pub fn page(view: &View, step: Step, first_time: bool, m: &dyn Measure, work: i32) -> Page {
    let make = |compact, across| arrange(view, step, first_time, m, compact, across);
    let normal = make(false, 1);
    if !glass::compact(normal.size.1, work) {
        return normal;
    }
    let small = make(true, 1);
    if small.size.1 <= work { small } else { make(true, 2) }
}

fn arrange(view: &View, step: Step, first_time: bool, m: &dyn Measure, compact: bool, across: usize) -> Page {
    let side = if compact { 24 } else { 32 };
    let mut f = Flow::new(m, compact, (side, WIDTH - side), if compact { 14 } else { 28 });
    if first_time {
        let reached = match step {
            Step::What => 1,
            Step::Shares => 2,
            Step::Stopping => 3,
            Step::Checks => 4,
        };
        f.put(PLAIN, Kind::Dashes(reached, 4), "", [f.left, f.y, f.width(), 4]);
        f.y += 4;
        f.gap(24);
    }
    if !compact {
        let hero = match step {
            Step::What => Kind::Mark,
            Step::Shares => Kind::Tile(Icon::Lock, Tone::Good),
            Step::Stopping => Kind::Tile(Icon::Stop, Tone::Good),
            Step::Checks => Kind::Tile(Icon::Tick, Tone::Good),
        };
        f.put(PLAIN, hero, "", [(WIDTH - 56) / 2, f.y, 56, 56]);
        f.y += 56;
        f.gap(16);
    }

    let mut blocks = view.blocks.as_slice();
    if let [title, rest @ ..] = blocks {
        let font = if step == Step::What { Font::Display } else { Font::Title };
        f.middle(PLAIN, font, Ink::Text, &title.text, f.width());
        blocks = rest;
    }
    if let [lead, rest @ ..] = blocks
        && lead.style == Style::Body
        && good(lead).is_none()
    {
        f.gap(8);
        let most = if compact { f.width() } else { LEAD };
        f.middle(PLAIN, Font::Body, Ink::Muted, &lead.text, most);
        blocks = rest;
    }
    f.gap(20);
    match step {
        Step::Shares => shares(&mut f, blocks, across),
        _ => rows(&mut f, blocks, step),
    }

    f.gap(24);
    let (y, high) = (f.y, f.button_height());
    if let Some(leave) = view.leave {
        let wide = f.button_width(&Kind::Quiet(None), leave);
        f.put(LEAVE, Kind::Quiet(None), leave, [f.left, y, wide, high]);
    }
    let main = Kind::Main((view.main == "Next").then_some(Icon::Next));
    let end = f.right - f.button_width(&main, view.main) - 8;
    if view.back {
        f.button(BACK, Kind::Quiet(None), "Back", end, (y, high));
    }
    f.button(MAIN, main, view.main, f.right, (y, high));
    f.y += high;
    f.page(WIDTH, if compact { 16 } else { 28 })
}

/// A line of the checks that found nothing wrong, without its tick: that is
/// in the tile before it.
fn good(block: &Block) -> Option<&str> {
    block.text.strip_prefix("\u{2713} ")
}

/// A heading and the text after it are one row, with an icon.
fn rows(f: &mut Flow, blocks: &[Block], step: Step) {
    let icons = match step {
        Step::What => [Icon::Look, Icon::Window, Icon::Hand, Icon::Mouse],
        _ => [Icon::Stop, Icon::Mouse, Icon::Warning, Icon::Warning],
    };
    let (mut left, mut n) = (blocks, 0);
    while let [block, rest @ ..] = left {
        left = rest;
        if n > 0 && block.style != Style::Muted {
            f.gap(20);
        }
        match (block.style, rest) {
            (Style::Heading, [text, after @ ..]) if text.style == Style::Body => {
                left = after;
                let off = step == Step::What && n == 3;
                let tone = if off { Tone::Off } else { Tone::Good };
                let keys = (step == Step::Stopping && n == 0).then_some("Esc Esc");
                let (icon, ink) = (icons[n.min(3)], if off { Ink::Muted } else { Ink::Text });
                row(
                    f,
                    (icon, tone),
                    &[(Font::Heading, ink, &block.text), (Font::Sub, Ink::Muted, &text.text)],
                    keys,
                );
                n += 1;
            }
            (Style::Muted, _) => {
                f.gap(20);
                f.middle(PLAIN, Font::Caption, Ink::Muted, &block.text, f.width());
            }
            (Style::Problem, _) => {
                row(
                    f,
                    (Icon::Warning, Tone::Stopped),
                    &[(Font::Body, Ink::Stopped, &block.text)],
                    None,
                );
                n += 1;
            }
            _ => {
                let text = good(block).unwrap_or(&block.text);
                row(f, (Icon::Tick, Tone::Good), &[(Font::Body, Ink::Text, text)], None);
                n += 1;
            }
        }
    }
}

fn row(f: &mut Flow, (icon, tone): (Icon, Tone), lines: &[(Font, Ink, &str)], keys: Option<&str>) {
    let tile = if f.compact { 32 } else { 40 };
    let words = f.left + tile + if f.compact { 12 } else { 16 };
    let caps = keys.map_or(0, |k| layout::keys_width(f.m, k));
    let wide = f.right - words - if caps > 0 { caps + 12 } else { 0 };
    let heights: Vec<i32> = lines
        .iter()
        .map(|(font, _, text)| f.height(*font, text, wide))
        .collect();
    let high = heights.iter().sum::<i32>();
    let inner = high.max(tile);
    f.put(
        PLAIN,
        Kind::Tile(icon, tone),
        "",
        [f.left, f.y + (inner - tile) / 2, tile, tile],
    );
    let mut y = f.y + (inner - high) / 2;
    for ((font, ink, text), high) in lines.iter().zip(heights) {
        f.put(PLAIN, Kind::Text(*font, *ink), text, [words, y, wide, high]);
        y += high;
    }
    if let Some(keys) = keys {
        let at = [
            f.right - caps,
            f.y + (inner - layout::CAP_HEIGHT) / 2,
            caps,
            layout::CAP_HEIGHT,
        ];
        f.put(PLAIN, Kind::Keys, keys, at);
    }
    f.y += inner;
}

/// Who receives it, then what holds for all of them.
fn shares(f: &mut Flow, blocks: &[Block], across: usize) {
    let is_text = |b: &&Block| b.style == Style::Body;
    let heading = blocks.first().filter(|b| b.style == Style::Heading);
    if let Some(heading) = heading {
        f.text(PLAIN, Font::Label, Ink::Muted, &heading.text);
        f.gap(8);
    }
    let rest = &blocks[usize::from(heading.is_some())..];
    let who = rest.iter().take_while(is_text).count();
    receivers(f, &rest[..who], across);
    let rest = &rest[who..];
    let last = rest.iter().rposition(|b| b.style == Style::Muted);
    for (n, block) in rest.iter().enumerate() {
        f.gap(12);
        if Some(n) == last {
            let (y, words) = (f.y, f.left + 16 + 10);
            let wide = f.right - words;
            let high = f.height(Font::Sub, &block.text, wide);
            f.put(
                PLAIN,
                Kind::Sign(Icon::Shield),
                "",
                [f.left, y + (high - 16) / 2, 16, 16],
            );
            f.put(
                PLAIN,
                Kind::Text(Font::Sub, Ink::Text),
                &block.text,
                [words, y, wide, high],
            );
            f.y += high;
        } else if block.style == Style::Problem {
            row(
                f,
                (Icon::Warning, Tone::Stopped),
                &[(Font::Body, Ink::Stopped, &block.text)],
                None,
            );
        } else {
            f.text(PLAIN, Font::Caption, Ink::Muted, &block.text);
        }
    }
}

/// A box with one line for each company, or `across` in a line.
fn receivers(f: &mut Flow, all: &[Block], across: usize) {
    const TILE: i32 = 32;
    let from = f.y;
    let (left, right) = (f.left + 16, f.right - 16);
    let place = f.parts.len();
    let pad = f.pick(8);
    f.y += pad;
    for (n, line) in all.chunks(across).enumerate() {
        if n > 0 {
            f.put(PLAIN, Kind::Line, "", [left, f.y, right - left, 1]);
        }
        let column = (right - left) / across as i32;
        let mut most = TILE;
        let top = f.y + pad;
        let mut words = Vec::new();
        for (i, block) in line.iter().enumerate() {
            let x = left + column * i as i32;
            let Some(name) = block.text.strip_prefix("\u{2022} ") else {
                // Nobody does: a sentence.
                let high = f.height(Font::Sub, &block.text, right - left);
                words.push((
                    Kind::Text(Font::Sub, Ink::Text),
                    block.text.as_str(),
                    [x, right - left, high],
                ));
                most = most.max(high);
                continue;
            };
            let from = x + TILE + 16;
            let wide = x + column - from - 8;
            let high = f.height(Font::Heading, name, wide);
            words.push((Kind::Receiver, name, [from, wide, high]));
            most = most.max(high);
        }
        for (kind, text, [x, wide, high]) in words {
            if kind == Kind::Receiver {
                let at = [x - TILE - 16, top + (most - TILE) / 2, TILE, TILE];
                f.put(PLAIN, Kind::Tile(Icon::Globe, Tone::Good), "", at);
            }
            f.put(PLAIN, kind, text, [x, top + (most - high) / 2, wide, high]);
        }
        f.y = top + most + pad;
    }
    f.y += pad;
    let at = [f.left, from, f.width(), f.y - from];
    f.put(PLAIN, Kind::Panel(16), "", at);
    // Under what is in it.
    let panel = f.parts.pop().expect("just put");
    f.parts.insert(place, panel);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::first_run::{Pages, Press};
    use crate::layout::fake::{Letters, check};
    use freefall_client_core::consent::Request;
    use freefall_windows::capability::Capability;
    use std::time::Duration;

    const NAMES: [&str; 5] = ["Anthropic", "OpenAI", "Google", "DeepSeek", "OpenRouter"];

    fn pages(n: usize, first_time: bool) -> Pages {
        let names: Vec<String> = NAMES[..n].iter().map(|s| s.to_string()).collect();
        Pages::new(Request {
            new: names.clone(),
            recipients: names,
            first_time,
        })
    }

    /// All that is said on a page, however it is painted.
    fn said(page: &Page) -> String {
        page.parts
            .iter()
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn all_words_are_there(view: &View, page: &Page, name: &str) {
        let said = said(page);
        for block in &view.blocks {
            let words = block.text.trim_start_matches(['\u{2022}', '\u{2713}', ' ']);
            assert!(said.contains(words), "{name}: {words}");
        }
    }

    #[test]
    fn every_page_says_all_of_it_on_every_screen() {
        let wrong = Capability {
            capture: Err("no screen".into()),
            ui_automation: Err("COM".into()),
            stop_keys: Ok(()),
            administrator: true,
        };
        for work in [464, 520, 600, 720, 1040] {
            let mut p = pages(2, true);
            let look = |p: &Pages, name: &str| {
                let view = p.view();
                let page = page(&view, p.page(), true, &Letters, work);
                check(&page, name);
                all_words_are_there(&view, &page, name);
                assert!(page.size.1 <= work, "{name}: {} of {work}", page.size.1);
            };
            look(&p, "welcome");
            let later = Press::Main(Duration::from_secs(1));
            p.press(later);
            look(&p, "shares");
            p.press(later);
            look(&p, "stopping");
            p.stored(Err("The disk is full.".into()));
            look(&p, "not kept");
            p.stored(Ok(()));
            look(&p, "checking");
            p.checked(wrong.clone());
            look(&p, "checked");
        }
    }

    #[test]
    fn who_receives_data_is_in_full_view_beside_i_agree() {
        for work in [464, 500, 560, 640, 720, 1040] {
            for n in 0..=NAMES.len() {
                for first_time in [true, false] {
                    let mut p = pages(n, first_time);
                    if first_time {
                        p.press(Press::Main(Duration::ZERO));
                    }
                    let view = p.view();
                    let page = page(&view, p.page(), first_time, &Letters, work);
                    let name = format!("{n} at {work}");
                    check(&page, &name);
                    all_words_are_there(&view, &page, &name);
                    assert!(page.size.1 <= work, "{name}: {}", page.size.1);
                    assert!(
                        !page.parts.iter().any(|p| matches!(p.kind, Kind::Area(_))),
                        "nothing scrolls"
                    );
                    let shown = page.parts.iter().filter(|p| p.kind == Kind::Receiver).count();
                    assert_eq!(shown, n);
                    let agree = page.parts.last().unwrap();
                    assert_eq!((agree.id, agree.text.as_str()), (MAIN, "I agree"));
                    assert_eq!(page.parts.iter().any(|p| p.id == BACK), first_time);
                }
            }
        }
    }
}
