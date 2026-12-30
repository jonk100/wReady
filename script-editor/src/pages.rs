//! Lays a script out on US Letter pages the way screenplays are printed, and writes the PDF.
//!
//! 12-point Courier has 10 characters to the inch and 6 lines to the inch, so a page is a
//! grid: 60 columns and 54 rows inside the margins.

use std::sync::LazyLock;

use anyhow::{Result, anyhow};
use krilla::Document;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Rect};
use krilla::metadata::Metadata;
use krilla::page::PageSettings;
use krilla::paint::Fill;
use krilla::text::{Font, TextDirection};
use regex::Regex;

use crate::blocks::{Block, Kind};

const COLUMNS: usize = 60;
const ROWS: usize = 54;
const CUE_COLUMN: usize = 22;
/// Light enough to read through when it is printed in black and white.
const MARKER: (u8, u8, u8) = (255, 238, 110);

/// How a letter is drawn: `*italic*`, `**bold**`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    Plain,
    Italic,
    Bold,
}

type Text = Vec<(char, Face)>;

#[derive(Debug, Clone, PartialEq)]
struct Line {
    column: usize,
    text: Text,
    /// Highlighted, for the actor who reads it.
    marked: bool,
}
impl Line {
    fn new(column: usize, text: Text) -> Line {
        Line {
            column,
            text,
            marked: false,
        }
    }
}

/// One printed page: its lines and the row each is on.
#[derive(Debug, Default)]
pub struct Page(Vec<(usize, Line)>);

/// A scene as it is printed.
pub struct Part<'a> {
    /// Printed at the top of a new page.
    pub episode: Option<String>,
    pub blocks: &'a [Block],
}

static EMPHASIS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\*\*(\S(?:.*?\S)??)\*\*|\*([^\s*](?:[^*]*[^\s*])?)\*").expect("a valid pattern")
});

fn faces(text: &str) -> Text {
    let mut out = Text::new();
    let mut from = 0;
    let mut add = |text: &str, face| out.extend(text.chars().map(|c| (c, face)));
    for found in EMPHASIS.captures_iter(text) {
        let whole = found.get(0).unwrap();
        add(&text[from..whole.start()], Face::Plain);
        match (found.get(1), found.get(2)) {
            (Some(bold), _) => add(bold.as_str(), Face::Bold),
            (_, Some(italic)) => add(italic.as_str(), Face::Italic),
            _ => {}
        }
        from = whole.end();
    }
    add(&text[from..], Face::Plain);
    out
}

/// Breaks text into lines, after spaces and dashes.
fn wrap(text: &str, column: usize, width: usize) -> Vec<Line> {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut left = faces(&words);
    let mut lines = Vec::new();
    while left.len() > width {
        let after_dash = |i: usize| matches!(left[i - 1].0, '-' | '–' | '—');
        let at = (1..=width)
            .rev()
            .find(|&i| left[i].0 == ' ' || after_dash(i))
            .unwrap_or(width);
        let mut rest = left.split_off(at);
        if rest[0].0 == ' ' {
            rest.remove(0);
        }
        lines.push(Line::new(column, left));
        left = rest;
    }
    if !left.is_empty() {
        lines.push(Line::new(column, left));
    }
    lines
}

/// The lines of one block on their place across the page.
fn lines_of(block: &Block) -> Vec<Line> {
    let capitals = || block.text.to_uppercase();
    match block.kind {
        Kind::Action => wrap(&block.text, 0, COLUMNS),
        Kind::Dialogue => wrap(&block.text, 10, 35),
        Kind::Parenthetical => wrap(&block.text, 16, 25),
        Kind::Character => wrap(&capitals(), CUE_COLUMN, 38),
        Kind::Scene => {
            let mut lines = wrap(&capitals(), 0, COLUMNS);
            for (_, face) in lines.iter_mut().flat_map(|line| &mut line.text) {
                *face = Face::Bold;
            }
            lines
        }
        Kind::Transition | Kind::ActBreak => {
            let mut lines = wrap(&capitals(), 0, COLUMNS);
            for line in &mut lines {
                let space = COLUMNS - line.text.len();
                line.column = if block.kind == Kind::Transition {
                    space
                } else {
                    space / 2
                };
            }
            lines
        }
    }
}

struct Layout {
    pages: Vec<Page>,
    /// The next free row on the last page.
    row: usize,
}

impl Layout {
    fn turn(&mut self) {
        self.pages.push(Page::default());
        self.row = 0;
    }
    /// Rows left on this page after `before` blank ones. Blank rows at the top are left out.
    fn room(&self, before: usize) -> usize {
        let used = if self.row == 0 { 0 } else { self.row + before };
        ROWS.saturating_sub(used)
    }
    fn put(&mut self, before: usize, lines: impl IntoIterator<Item = Line>) {
        if self.row > 0 {
            self.row += before;
        }
        for line in lines {
            self.pages
                .last_mut()
                .expect("there is a page")
                .0
                .push((self.row, line));
            self.row += 1;
        }
    }

    /// Places a paragraph. Split over two pages, it has at least two lines on each.
    fn paragraph(&mut self, mut before: usize, mut lines: Vec<Line>) {
        loop {
            let room = self.room(before);
            if lines.len() <= room {
                return self.put(before, lines);
            }
            let at = room.min(lines.len().saturating_sub(2));
            if at >= 2 {
                let rest = lines.split_off(at);
                self.put(before, std::mem::replace(&mut lines, rest));
            }
            self.turn();
            before = 0;
        }
    }

    /// Places a speech. Split over two pages, it says (MORE) and then the name again.
    fn speech(&mut self, mut before: usize, cue: Option<&Block>, body: &[Block], marked: bool) {
        let lines_of = |block: &Block| {
            let lines = lines_of(block).into_iter();
            lines
                .map(|line| Line { marked, ..line })
                .collect::<Vec<_>>()
        };
        let mut name = cue.map(lines_of).unwrap_or_default();
        let mut lines: Vec<(Line, Kind)> = body
            .iter()
            .flat_map(|block| lines_of(block).into_iter().map(|line| (line, block.kind)))
            .collect();
        let named = !name.is_empty();
        loop {
            let room = self.room(before);
            if name.len() + lines.len() <= room {
                self.put(before, name);
                return self.put(0, lines.into_iter().map(|(line, _)| line));
            }
            let mut at = room
                .saturating_sub(name.len() + usize::from(named))
                .min(lines.len().saturating_sub(2));
            // A parenthetical belongs with the words after it
            while at > 0 && lines[at - 1].1 == Kind::Parenthetical {
                at -= 1;
            }
            // Not even a whole page is enough to do it nicely
            if at < 2 && self.row == 0 {
                at = room - name.len() - 1;
            }
            if at >= 2 {
                let rest = lines.split_off(at);
                self.put(before, name);
                self.put(0, lines.into_iter().map(|(line, _)| line));
                lines = rest;
                name = Vec::new();
                if let Some(cue) = cue {
                    let more = wrap("(MORE)", CUE_COLUMN, 38).into_iter();
                    self.put(0, more.map(|line| Line { marked, ..line }));
                    let mut again = cue.clone();
                    if !again
                        .text
                        .to_uppercase()
                        .replace('’', "'")
                        .contains("(CONT'D)")
                    {
                        again.text += " (CONT'D)";
                    }
                    name = lines_of(&again);
                }
            }
            self.turn();
            before = 0;
        }
    }
}

/// The printed pages of a script, without its title page.
pub fn lay_out(parts: &[Part]) -> Vec<Page> {
    lay_out_for(parts, |_| false)
}

/// The printed pages for someone who reads aloud: speeches under a name that is `mine` are
/// highlighted. Everything is in the same place as in the script without it.
pub fn lay_out_for(parts: &[Part], mine: impl Fn(&str) -> bool) -> Vec<Page> {
    let mut layout = Layout {
        pages: vec![Page::default()],
        row: 0,
    };
    for part in parts {
        if let Some(episode) = &part.episode {
            if layout.row > 0 {
                layout.turn();
            }
            let title = Block {
                kind: Kind::ActBreak,
                text: episode.clone(),
                source: None,
            };
            layout.put(0, lines_of(&title));
        }
        let blocks: Vec<&Block> = part
            .blocks
            .iter()
            .filter(|b| !b.text.trim().is_empty())
            .collect();
        let mut index = 0;
        while index < blocks.len() {
            let block = blocks[index];
            let before = if index == 0 { 2 } else { 1 };
            index += 1;
            if block.kind == Kind::Character || block.kind.in_speech() {
                let cue = (block.kind == Kind::Character).then_some(block);
                let start = if cue.is_some() { index } else { index - 1 };
                while index < blocks.len() && blocks[index].kind.in_speech() {
                    index += 1;
                }
                let body: Vec<Block> = blocks[start..index].iter().map(|b| (*b).clone()).collect();
                let marked = cue.is_some_and(|cue| mine(&cue.text));
                layout.speech(before, cue, &body, marked);
                continue;
            }
            let lines = lines_of(block);
            // A heading is never the last thing on a page
            if block.kind == Kind::Scene && layout.room(before) < lines.len() + 4 {
                layout.turn();
            }
            layout.paragraph(before, lines);
        }
    }
    layout.pages
}

pub static PLAIN: &[u8] = include_bytes!("../fonts/CourierPrime-Regular.ttf");
pub static ITALIC: &[u8] = include_bytes!("../fonts/CourierPrime-Italic.ttf");
pub static BOLD: &[u8] = include_bytes!("../fonts/CourierPrime-Bold.ttf");

/// Where the letters of a line start on the paper.
fn place(row: usize, column: usize) -> (f32, f32) {
    (108.0 + 7.2 * column as f32, 81.0 + 12.0 * row as f32)
}

/// Writes the PDF: a title page and then the numbered pages. `readers` is whose copy it is, if
/// it is someone's.
pub fn pdf(title: &str, subtitle: &str, readers: &str, pages: &[Page]) -> Result<Vec<u8>> {
    let font = |data: &'static [u8]| {
        Font::new(data.to_vec().into(), 0).ok_or_else(|| anyhow!("A font can't be read"))
    };
    let (plain, italic, bold) = (font(PLAIN)?, font(ITALIC)?, font(BOLD)?);

    let mut document = Document::new();
    document.set_metadata(
        Metadata::new()
            .title(match subtitle {
                "" => title.to_string(),
                subtitle => format!("{title}: {subtitle}"),
            })
            .language("en".into()),
    );
    let centered = |row: usize, text: &str| {
        let text = faces(text);
        (row, Line::new(COLUMNS.saturating_sub(text.len()) / 2, text))
    };
    let mut front = vec![centered(18, &title.to_uppercase()), centered(20, subtitle)];
    for (row, line) in (24..).zip(wrap(readers, 0, 45)) {
        let text: String = line.text.iter().map(|(c, _)| c).collect();
        let (row, line) = centered(row, &text);
        front.push((
            row,
            Line {
                marked: true,
                ..line
            },
        ));
    }
    let front = Page(front);

    for (number, page) in std::iter::once(&front).chain(pages).enumerate() {
        let letter = PageSettings::from_wh(612.0, 792.0).ok_or_else(|| anyhow!("No page size"))?;
        let mut sheet = document.start_page_with(letter);
        let mut surface = sheet.surface();
        // Behind the letters, so they stay black
        let (red, green, blue) = MARKER;
        surface.set_fill(Some(Fill {
            paint: rgb::Color::new(red, green, blue).into(),
            ..Fill::default()
        }));
        for (row, line) in page.0.iter().filter(|(_, line)| line.marked) {
            let (x, y) = place(*row, line.column);
            let width = 7.2 * line.text.len() as f32;
            let mut path = PathBuilder::new();
            if let Some(rect) = Rect::from_xywh(x - 3.0, y - 9.0, width + 6.0, 12.0) {
                path.push_rect(rect);
            }
            if let Some(path) = path.finish() {
                surface.draw_path(&path);
            }
        }
        surface.set_fill(None);
        let mut draw = |x: f32, y: f32, text: &str, face| {
            let font = match face {
                Face::Plain => &plain,
                Face::Italic => &italic,
                Face::Bold => &bold,
            };
            let at = Point::from_xy(x, y);
            surface.draw_text(
                at,
                font.clone(),
                12.0,
                text,
                false,
                TextDirection::LeftToRight,
            );
        };
        if number > 0 {
            let label = format!("{number}.");
            draw(540.0 - 7.2 * label.len() as f32, 45.0, &label, Face::Plain);
        }
        for (row, line) in &page.0 {
            let mut column = line.column;
            for run in line.text.chunk_by(|a, b| a.1 == b.1) {
                let text: String = run.iter().map(|(c, _)| c).collect();
                let (x, y) = place(*row, column);
                draw(x, y, &text, run[0].1);
                column += run.len();
            }
        }
        surface.finish();
        sheet.finish();
    }
    document
        .finish()
        .map_err(|error| anyhow!("The PDF can't be made: {error:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(kind: Kind, text: impl Into<String>) -> Block {
        Block {
            kind,
            text: text.into(),
            source: None,
        }
    }
    fn show(page: &Page) -> Vec<String> {
        page.0
            .iter()
            .map(|(_, line)| line.text.iter().map(|(c, _)| c).collect())
            .collect()
    }
    fn pages(blocks: &[Block]) -> Vec<Page> {
        lay_out(&[Part {
            episode: None,
            blocks,
        }])
    }
    /// One-line paragraphs that leave `free` rows on the first page.
    fn filled(free: usize) -> Vec<Block> {
        let mut blocks = vec![block(Kind::Action, "x"); (ROWS - free).div_ceil(2)];
        if (ROWS - free).is_multiple_of(2) {
            blocks[0].text = format!("{} y", "x".repeat(60));
        }
        blocks
    }

    #[test]
    fn long_text_breaks_after_spaces_and_dashes() {
        let lines = wrap("one two three-four five—six", 0, 10);
        let text: Vec<String> = lines
            .iter()
            .map(|l| l.text.iter().map(|(c, _)| c).collect())
            .collect();
        assert_eq!(text, ["one two", "three-four", "five—six"]);
        assert_eq!(wrap(&"x".repeat(25), 0, 10).len(), 3);
    }

    #[test]
    fn stars_become_italics_and_bold() {
        let run = |text| {
            let text = faces(text);
            text.chunk_by(|a, b| a.1 == b.1)
                .map(|run| (run.iter().map(|(c, _)| c).collect::<String>(), run[0].1))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            run("a *b c* **d**"),
            [
                ("a ".into(), Face::Plain),
                ("b c".into(), Face::Italic),
                (" ".into(), Face::Plain),
                ("d".into(), Face::Bold)
            ]
        );
        assert_eq!(run("2 * 3 * 4"), [("2 * 3 * 4".into(), Face::Plain)]);
    }

    #[test]
    fn a_split_speech_says_more_and_continued() {
        let mut blocks = filled(6);
        blocks.push(block(Kind::Character, "John"));
        blocks.push(block(Kind::Dialogue, "word ".repeat(7 * 8)));
        let pages = pages(&blocks);
        assert_eq!(pages.len(), 2);
        assert_eq!(show(&pages[0]).last().unwrap(), "(MORE)");
        let second = show(&pages[1]);
        assert_eq!(second[0], "JOHN (CONT'D)");
        let lines = show(&pages[0])
            .iter()
            .chain(&second)
            .filter(|l| l.starts_with("word"))
            .count();
        assert_eq!(lines, 8);
    }

    #[test]
    fn a_reader_gets_the_same_pages_with_their_speeches_marked() {
        let mut blocks = filled(6);
        blocks.push(block(Kind::Character, "John"));
        blocks.push(block(Kind::Dialogue, "word ".repeat(7 * 8)));
        blocks.push(block(Kind::Character, "Paul"));
        blocks.push(block(Kind::Parenthetical, "(low)"));
        blocks.push(block(Kind::Dialogue, "Yes."));
        let parts = [Part {
            episode: None,
            blocks: &blocks,
        }];
        let marked = |pages: &[Page]| -> Vec<String> {
            let lines = pages.iter().flat_map(|page| &page.0);
            let lines = lines.filter(|(_, line)| line.marked);
            lines
                .map(|(_, line)| line.text.iter().map(|(c, _)| c).collect())
                .collect()
        };
        let plain = lay_out(&parts);
        let paul = lay_out_for(&parts, |cue| cue == "Paul");
        assert_eq!(
            plain.iter().map(show).collect::<Vec<_>>(),
            paul.iter().map(show).collect::<Vec<_>>()
        );
        assert!(marked(&plain).is_empty());
        assert_eq!(marked(&paul), ["PAUL", "(low)", "Yes."]);
        // Also where a speech goes on on the next page
        let john = marked(&lay_out_for(&parts, |cue| cue == "John"));
        assert_eq!(john.len(), 1 + 8 + 2);
        assert!(john.contains(&"(MORE)".into()) && john.contains(&"JOHN (CONT'D)".into()));
    }

    #[test]
    fn a_heading_or_a_name_is_never_last_on_a_page() {
        let after = [
            vec![block(Kind::Action, "Rain.")],
            vec![
                block(Kind::Scene, "int. shed"),
                block(Kind::Action, "Rain."),
            ],
            vec![
                block(Kind::Character, "John"),
                block(Kind::Parenthetical, "(low)"),
                block(Kind::Dialogue, "word ".repeat(40)),
            ],
        ];
        for end in after {
            for free in 0..12 {
                let mut blocks = filled(free);
                blocks.extend(end.clone());
                for page in pages(&blocks) {
                    assert!(page.0.iter().all(|(row, _)| *row < ROWS));
                    let last = show(&page).pop().unwrap();
                    assert!(
                        !["INT. SHED", "JOHN", "(low)"].contains(&last.as_str()),
                        "{free}: {last}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_paragraph_longer_than_a_page_carries_on() {
        let pages = pages(&[block(Kind::Action, "word ".repeat(12 * 120))]);
        assert_eq!(
            pages.iter().map(|page| page.0.len()).collect::<Vec<_>>(),
            [54, 54, 12]
        );
    }
}
