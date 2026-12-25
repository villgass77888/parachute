//! The written answer: a small part of Markdown (headings, paragraphs, lists,
//! numbered steps, fenced code, rules), and the same as plain text for a window
//! that shows only text. Links are plain text before they get here.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// 1 to 3.
    Heading(u8, String),
    Paragraph(String),
    Bullet(String),
    Numbered(u32, String),
    Code(String),
    Rule,
}

/// `line` after `marker` and the space that must follow it.
fn after<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(marker)?;
    rest.starts_with([' ', '\t']).then(|| rest.trim_start())
}

fn numbered(line: &str) -> Option<Block> {
    let end = line.find(|c: char| !c.is_ascii_digit())?;
    let n = line[..end].parse().ok().filter(|_| end <= 3)?;
    let text = after(&line[end..], ".").or_else(|| after(&line[end..], ")"))?;
    Some(Block::Numbered(n, text.into()))
}

fn one_line(line: &str) -> Option<Block> {
    if line == "---" || line == "***" {
        return Some(Block::Rule);
    }
    let heading = |(level, marker)| after(line, marker).map(|t| Block::Heading(level, t.into()));
    let bullet = |marker| after(line, marker).map(|t| Block::Bullet(t.into()));
    [(1, "#"), (2, "##"), (3, "###")]
        .into_iter()
        .find_map(heading)
        .or_else(|| ["-", "*", "\u{2022}"].into_iter().find_map(bullet))
        .or_else(|| numbered(line))
}

pub fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    let close = |paragraph: &mut Vec<&str>, out: &mut Vec<Block>| {
        if !paragraph.is_empty() {
            out.push(Block::Paragraph(std::mem::take(paragraph).join(" ")));
        }
    };
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with("```") {
            close(&mut paragraph, &mut out);
            code = match code.take() {
                Some(lines) => {
                    out.push(Block::Code(lines.join("\n")));
                    None
                }
                None => Some(Vec::new()),
            };
        } else if let Some(lines) = &mut code {
            lines.push(raw);
        } else if line.is_empty() {
            close(&mut paragraph, &mut out);
        } else if let Some(block) = one_line(line) {
            close(&mut paragraph, &mut out);
            out.push(block);
        } else {
            paragraph.push(line);
        }
    }
    // A fence that never closes holds the rest.
    out.extend(code.map(|lines| Block::Code(lines.join("\n"))));
    close(&mut paragraph, &mut out);
    out
}

/// Without the marks of bold and code: `**` and backticks that come in pairs.
fn unmarked(text: &str) -> String {
    let mut out = text.to_string();
    for mark in ["**", "`"] {
        let parts: Vec<&str> = out.split(mark).collect();
        // An odd one out stays: it is not a mark.
        let pairs = (parts.len() - 1) / 2 * 2;
        let (marked, rest) = parts.split_at(pairs + 1);
        let mut joined = marked.concat();
        for part in rest {
            joined.push_str(mark);
            joined.push_str(part);
        }
        out = joined;
    }
    out
}

/// The answer as plain text, one line for each paragraph and list entry.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut before: Option<Block> = None;
    for block in blocks(text) {
        let list = |b: &Block| matches!(b, Block::Bullet(_) | Block::Numbered(..));
        if let Some(before) = &before {
            // Lists stay together; anything else gets an empty line between.
            let close = (list(before) && list(&block)) || matches!(before, Block::Heading(..));
            out.push_str(if close { "\n" } else { "\n\n" });
        }
        match &block {
            Block::Heading(_, t) | Block::Paragraph(t) => out.push_str(&unmarked(t)),
            Block::Bullet(t) => out.push_str(&format!("\u{2022} {}", unmarked(t))),
            Block::Numbered(n, t) => out.push_str(&format!("{n}. {}", unmarked(t))),
            Block::Code(t) => {
                let lines: Vec<String> = t.lines().map(|l| format!("    {l}")).collect();
                out.push_str(&lines.join("\n"));
            }
            Block::Rule => out.push_str(&"\u{2500}".repeat(12)),
        }
        before = Some(block);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: &str = "## Export a PDF\nOpen the file first.\nIt must be saved.\n\n1. Choose File > Export.\n2) Pick `PDF`.\n- Quality: **Best**\n* Pages: All\n```\ncmd+shift+e\n  indented\n```\n---\nDone.";

    #[test]
    fn a_short_answer_is_one_paragraph() {
        let text = "The **Search** box is at the top.";
        assert_eq!(blocks(text), [Block::Paragraph(text.into())]);
        assert_eq!(plain(text), "The Search box is at the top.");
        assert_eq!((blocks(""), plain(" \n ")), (vec![], String::new()));
    }

    #[test]
    fn a_long_answer_keeps_its_structure() {
        let s = String::from;
        assert_eq!(
            blocks(LONG),
            [
                Block::Heading(2, s("Export a PDF")),
                Block::Paragraph(s("Open the file first. It must be saved.")),
                Block::Numbered(1, s("Choose File > Export.")),
                Block::Numbered(2, s("Pick `PDF`.")),
                Block::Bullet(s("Quality: **Best**")),
                Block::Bullet(s("Pages: All")),
                Block::Code(s("cmd+shift+e\n  indented")),
                Block::Rule,
                Block::Paragraph(s("Done.")),
            ]
        );
        assert_eq!(blocks(&LONG.replace('\n', "\r\n")).len(), 9);
        assert_eq!(
            plain(LONG),
            "Export a PDF\nOpen the file first. It must be saved.\n\n1. Choose File > Export.\n2. Pick PDF.\n\
             \u{2022} Quality: Best\n\u{2022} Pages: All\n\n    cmd+shift+e\n      indented\n\n\
             \u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\n\nDone."
        );
    }

    #[test]
    fn what_only_looks_like_a_mark_stays() {
        for text in [
            "#hashtag",
            "-5 degrees",
            "2026. was a year",
            "#### deep",
            "1.5 litres",
            "*bold* words",
            "2 * 3 ** 4",
            "a ` b",
        ] {
            assert_eq!(blocks(text), [Block::Paragraph(text.into())], "{text}");
            assert_eq!(plain(text), text);
        }
        assert_eq!(plain("`a` ` b"), "a ` b");
        assert_eq!(blocks("```\nnever closed"), [Block::Code("never closed".into())]);
        assert_eq!(blocks("a\n# b\nc").len(), 3);
    }
}
