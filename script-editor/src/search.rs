//! Finds words in the script and in what is written down about it, and gives a name another
//! one everywhere.
//!
//! Looking for words is lenient: capitals and curly quotes don't matter. Replacing isn't:
//! only whole words with the same capitals, or all in capitals as above a speech and in
//! headings, so a new name for Mark leaves "mark my words" alone.

use std::collections::HashMap;
use std::ops::Range;

use crate::blocks::{Block, Kind};
use crate::insight::Spot;
use crate::threads;

/// How much of a line stands before the words that were found.
const LEAD: usize = 24;
/// How much of the text before the words of a note is kept with it.
const BEFORE: usize = 40;

/// Phones type curly quotes and long dashes, and older scenes have straight ones.
fn plain(c: char) -> char {
    match c {
        '‘' | '’' => '\'',
        '“' | '”' => '"',
        '–' | '—' => '-',
        '\u{a0}' => ' ',
        c => c,
    }
}
fn lower(c: char) -> char {
    plain(c).to_lowercase().next().unwrap_or(c)
}

/// What to look for.
#[derive(Debug, Clone, PartialEq)]
pub struct Words {
    /// Each way it can be written.
    ways: Vec<Vec<char>>,
    /// Whether only the same capitals count, and only whole words.
    exact: bool,
    whole: bool,
}
impl Words {
    /// Anything that looks like it, also inside other words.
    pub fn like(text: &str) -> Option<Words> {
        let way: Vec<char> = text.trim().chars().map(lower).collect();
        (!way.is_empty()).then(|| Words {
            ways: vec![way],
            exact: false,
            whole: false,
        })
    }

    /// Whole words that look like it, with any capitals.
    pub fn whole(text: &str) -> Option<Words> {
        let words = Words::like(text)?;
        Some(Words {
            whole: true,
            ..words
        })
    }

    /// A name as it is written here, or all in capitals.
    pub fn exactly(text: &str) -> Option<Words> {
        let way = |text: &str| text.chars().map(plain).collect::<Vec<char>>();
        let text = text.trim();
        let mut ways = vec![way(text), way(&text.to_uppercase())];
        ways.dedup();
        (!text.is_empty()).then_some(Words {
            ways,
            exact: true,
            whole: true,
        })
    }

    /// How long it is when the text starts with it.
    fn starts(&self, text: &str) -> Option<usize> {
        let same = |c: char| if self.exact { plain(c) } else { lower(c) };
        self.ways.iter().find_map(|way| {
            let mut chars = text.char_indices();
            let begins = way
                .iter()
                .all(|wanted| chars.next().is_some_and(|(_, c)| same(c) == *wanted));
            begins.then(|| chars.next().map_or(text.len(), |(at, _)| at))
        })
    }

    /// Every place in a text, in bytes.
    pub fn find(&self, text: &str) -> Vec<Range<usize>> {
        let mut found: Vec<Range<usize>> = Vec::new();
        let mut before = ' ';
        for (at, c) in text.char_indices() {
            let free = found.last().is_none_or(|last| last.end <= at);
            if free
                && !(self.whole && before.is_alphanumeric() && c.is_alphanumeric())
                && let Some(length) = self.starts(&text[at..])
            {
                let end = at + length;
                let ends = text[at..end].chars().next_back();
                let goes_on = ends.is_some_and(char::is_alphanumeric)
                    && text[end..]
                        .chars()
                        .next()
                        .is_some_and(char::is_alphanumeric);
                if !(self.whole && goes_on) {
                    found.push(at..end);
                }
            }
            before = c;
        }
        found
    }
}

/// One place in a scene, which stays the same place when other lines change.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub scene: String,
    line: String,
    /// Which one it is of the lines that say the same, and of the places in its line.
    nth: (usize, usize),
}

/// Words that were found in a scene.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub place: Place,
    /// The line of the scene, counted from 0.
    pub line: usize,
    pub at: Range<usize>,
    /// The line, and for a name above a speech how the speech begins.
    pub text: String,
    pub speech: String,
}
impl Hit {
    /// Its place in the line as the typing area counts: in UTF-16.
    pub fn span(&self) -> (usize, usize) {
        let units = |text: &str| text.encode_utf16().count();
        let start = units(&self.text[..self.at.start]);
        (start, start + units(&self.text[self.at.clone()]))
    }
}

/// The text just before the words, the words, and the rest of the line.
pub fn around(text: &str, at: &Range<usize>) -> (String, String, String) {
    let lead = &text[..at.start];
    let skip = lead.chars().count().saturating_sub(LEAD);
    let lead = if skip > 0 {
        let cut: String = lead.chars().skip(skip).collect();
        // From the start of a word, unless the words found are inside a very long one
        let cut = cut.split_once(' ').map_or(cut.as_str(), |(_, rest)| rest);
        format!("…{cut}")
    } else {
        lead.to_string()
    };
    (lead, text[at.clone()].into(), text[at.end..].into())
}

pub fn in_scene(words: &Words, scene: &str, blocks: &[Block]) -> Vec<Hit> {
    let mut hits = Vec::new();
    let mut same: HashMap<String, usize> = HashMap::new();
    for (line, block) in blocks.iter().enumerate() {
        let found = words.find(&block.text);
        if found.is_empty() {
            continue;
        }
        let text = block.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let nth = same.entry(text.clone()).or_default();
        let speech = blocks
            .get(line + 1)
            .filter(|next| block.kind == Kind::Character && next.kind.in_speech());
        for (index, at) in found.into_iter().enumerate() {
            hits.push(Hit {
                place: Place {
                    scene: scene.into(),
                    line: text.clone(),
                    nth: (*nth, index),
                },
                line,
                at,
                text: block.text.clone(),
                speech: speech.map(|next| next.text.clone()).unwrap_or_default(),
            });
        }
        *nth += 1;
    }
    hits
}

/* ── What is written down about the script ── */

/// A file that isn't the text of a scene.
#[derive(Debug, Clone, PartialEq)]
pub struct Text {
    pub kind: &'static str,
    pub id: String,
    pub raw: String,
}

/// The folder of the file that says what the script is: its own.
pub const ABOUT: &str = ".";

/// What can be replaced together outside the text of the scenes.
pub const GROUPS: [(&str, &[&str]); 9] = [
    (
        "Titles and summaries",
        &[ABOUT, "scenes", "episodes", "sequences"],
    ),
    ("Characters", &["characters"]),
    ("Locations", &["locations"]),
    ("Threads", &["threads"]),
    ("Ideas", &["ideas"]),
    ("Notes on scenes", &["notes"]),
    ("Beats", &["beats"]),
    ("Plots", &["plots"]),
    ("Scenes that were cut", &["cut-scenes"]),
];

/// The places in a line of a note, without those in the address of a link.
fn in_line(words: &Words, line: &str) -> Vec<Range<usize>> {
    let mut found = words.find(line);
    found.retain(|at| {
        let ends = |c: char| c.is_whitespace() || "\"'()<>[]".contains(c);
        let start = line[..at.start].rfind(ends);
        let word = &line[start.map_or(0, |start| start + 1)..];
        let word = &word[..word.find(ends).unwrap_or(word.len())];
        !word.starts_with('/') && !word.contains("://")
    });
    found
}

/// Where the facts at the top of a file end, with any kind of line ends.
fn facts_end(kind: &str, raw: &str) -> usize {
    let mut lines = raw.split_inclusive('\n');
    let first = lines.next().unwrap_or_default();
    // An idea is only words, whatever it starts with
    if kind == "ideas" || first.trim_end() != "---" {
        return 0;
    }
    let mut end = first.len();
    for line in lines {
        end += line.len();
        if line.trim_end() == "---" {
            return end;
        }
    }
    0
}

/// The name of a fact and where what it says begins.
fn fact(line: &str) -> (&str, usize) {
    let start = line.len() - line.trim_start_matches([' ', '-']).len();
    let name = line[start..].split(':').next().unwrap_or_default();
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if name.is_empty() || !name.chars().all(is_name) || !line[start + name.len()..].starts_with(':')
    {
        return ("", start);
    }
    (name, start + name.len() + 1)
}

/// What can be read in a file when looking for words, line by line.
fn readable(text: &Text) -> Vec<String> {
    let (facts, words) = text.raw.split_at(facts_end(text.kind, &text.raw));
    let facts = facts.lines().filter_map(|line| {
        let (name, start) = fact(line);
        let says = line[start..].trim().trim_matches(['"', '\'']);
        // Names of files and of choices, such as `show/bob` and `historical_figure`
        let code = !says.contains(' ') && says.contains(['/', '_', '-']);
        let own = text.kind != "notes" && !matches!(name, "project" | "created" | "effect");
        (own && !code && !says.is_empty()).then(|| says.replace("\\\"", "\""))
    });
    let words = words.lines().map(|line| {
        let line = line.trim().trim_start_matches(['#', '-', '*', '>', ' ']);
        line.replace("**", "")
    });
    facts.chain(words).collect()
}

/// A file with the words in it: the first line that has them, and how many places there are.
#[derive(Debug, Clone, PartialEq)]
pub struct Mention {
    pub kind: &'static str,
    pub id: String,
    pub line: String,
    pub at: Range<usize>,
    pub count: usize,
}

pub fn in_text(words: &Words, text: &Text) -> Option<Mention> {
    let mut first = None;
    let mut count = 0;
    for line in readable(text) {
        let found = in_line(words, &line);
        count += found.len();
        if let (None, Some(at)) = (&first, found.into_iter().next()) {
            first = Some((line, at));
        }
    }
    let (line, at) = first?;
    Some(Mention {
        kind: text.kind,
        id: text.id.clone(),
        line,
        at,
        count,
    })
}

/* ── Another name ── */

/// A name and what comes in its place.
#[derive(Debug, Clone, PartialEq)]
pub struct Rename {
    words: Words,
    old: String,
    new: String,
}

/// Facts that a name never is in, though a word like "Day" can be: the website only knows
/// certain choices for them. A heading follows the text of its scene.
const CHOICES: [&str; 5] = ["intOrExt", "timeOfDay", "plotLevel", "beatType", "heading"];

impl Rename {
    pub fn new(old: &str, new: &str) -> Option<Rename> {
        Some(Rename {
            words: Words::exactly(old)?,
            old: old.trim().chars().map(plain).collect(),
            new: new.split_whitespace().collect::<Vec<_>>().join(" "),
        })
    }

    /// Words without a capital are only replaced in the script. The notes have too many that
    /// mean something to the website, such as `supporting`.
    pub fn is_name(&self) -> bool {
        self.old.chars().any(char::is_uppercase)
    }

    fn instead(&self, found: &str) -> String {
        if found.chars().map(plain).eq(self.old.chars()) {
            self.new.clone()
        } else {
            self.new.to_uppercase()
        }
    }

    /// A text with other words in these places. `fit` makes them fit in, such as in quotes.
    fn put(&self, text: &str, places: &[Range<usize>], fit: impl Fn(String) -> String) -> String {
        let mut out = String::new();
        let mut last = 0;
        for at in places {
            out.push_str(&text[last..at.start]);
            out.push_str(&fit(self.instead(&text[at.clone()])));
            last = at.end;
        }
        out + &text[last..]
    }

    /// Changes the lines of a scene, except in these places. Returns in how many places, and
    /// what was where, for the notes on it.
    pub fn in_blocks(&self, scene: &str, blocks: &mut [Block], except: &[Place]) -> Moved {
        let mut hits = in_scene(&self.words, scene, blocks);
        hits.retain(|hit| !except.contains(&hit.place));
        let mut moved = Moved::default();
        for (line, block) in blocks.iter_mut().enumerate() {
            let own = hits.iter().filter(|hit| hit.line == line);
            let places: Vec<Range<usize>> = own.map(|hit| hit.at.clone()).collect();
            if line > 0 {
                moved.old.push('\n');
                moved.new.push('\n');
            }
            let (old, new) = (moved.old.len(), moved.new.len());
            let mut from = 0;
            for at in places {
                moved.new.push_str(&block.text[from..at.start]);
                let start = moved.new.len();
                moved.new.push_str(&self.instead(&block.text[at.clone()]));
                let now = start..moved.new.len();
                moved.places.push((old + at.start..old + at.end, now));
                from = at.end;
            }
            moved.new.push_str(&block.text[from..]);
            moved.old.push_str(&block.text);
            block.text = moved.new[new..].to_string();
        }
        moved
    }

    /// Changes a file. Only the facts of a scene: its text is in [`Rename::in_blocks`].
    pub fn in_file(&self, kind: &str, raw: &str) -> (String, usize) {
        if !self.is_name() {
            return (raw.to_string(), 0);
        }
        let (facts, words) = raw.split_at(facts_end(kind, raw));
        let mut out = String::with_capacity(raw.len());
        let mut count = 0;
        // What a note is about follows the scene
        for line in facts.split_inclusive('\n') {
            let (name, start) = fact(line);
            let (before, says) = line.split_at(start);
            let places = if kind == "notes" || CHOICES.contains(&name) {
                Vec::new()
            } else {
                in_line(&self.words, says)
            };
            count += places.len();
            let quote = says.trim_start().chars().next();
            out.push_str(before);
            out.push_str(&self.put(says, &places, |new| match quote {
                Some('"') => new.replace('\\', "\\\\").replace('"', "\\\""),
                Some('\'') => new.replace('\'', "''"),
                _ => new,
            }));
        }
        if kind == "scenes" {
            return (out + words, count);
        }
        for line in words.split_inclusive('\n') {
            let places = in_line(&self.words, line);
            count += places.len();
            out.push_str(&self.put(line, &places, |new| new));
        }
        (out, count)
    }
}

/// A scene before and after a name in it changed.
#[derive(Debug, Default)]
pub struct Moved {
    old: String,
    new: String,
    places: Vec<(Range<usize>, Range<usize>)>,
}
impl Moved {
    pub fn count(&self) -> usize {
        self.places.len()
    }

    /// The same words of a note after the change, if they are in the scene.
    pub fn follow(&self, spot: &Spot) -> Option<Spot> {
        let lead: Vec<char> = spot.before.chars().rev().map(lower).collect();
        let like = |at: &Range<usize>| {
            let before = self.old[..at.start].chars().rev().map(lower);
            before.zip(&lead).take_while(|(a, b)| a == *b).count()
        };
        // The first one of those with the same text before them
        let mut found = Words::like(&spot.words)?.find(&self.old);
        found.reverse();
        let at = found.into_iter().max_by_key(like)?;
        // A change that is only partly in the words goes along whole
        let now = |place: usize, end: bool| {
            let mut shift = (0, 0);
            for (old, new) in &self.places {
                if old.start >= place {
                    break;
                }
                if old.end > place {
                    return if end { new.end } else { new.start };
                }
                shift = (old.end, new.end);
            }
            place - shift.0 + shift.1
        };
        let (start, end) = (now(at.start, false), now(at.end, true));
        let before = &self.new[..start];
        let skip = before.chars().count().saturating_sub(BEFORE);
        Some(Spot {
            words: self.new[start..end].to_string(),
            before: before.chars().skip(skip).collect(),
        })
    }
}

/// Whether the facts of a file can still be read after a change, if they could before.
pub fn still_reads(before: &str, after: &str) -> bool {
    let reads = |raw: &str| {
        let raw = raw.replace("\r\n", "\n");
        let facts = threads::facts(&raw);
        facts.is_empty() || serde_saphyr::from_str::<serde_json::Value>(facts).is_ok()
    };
    !reads(before) || reads(after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::{From, parse};

    fn places(words: Option<Words>, text: &str) -> Vec<&str> {
        let found = words.unwrap().find(text).into_iter();
        found.map(|at| &text[at]).collect()
    }

    #[test]
    fn looking_is_lenient_and_replacing_is_not() {
        let text = "Mark, MARK’s “mark” on Denmark. Marks! İMark";
        let all = places(Words::like(" mark "), text);
        assert_eq!(all, ["Mark", "MARK", "mark", "mark", "Mark", "Mark"]);
        assert_eq!(places(Words::exactly("Mark"), text), ["Mark", "MARK"]);
        assert_eq!(places(Words::whole("Mark"), text), ["Mark", "MARK", "mark"]);
        assert_eq!(
            places(Words::like("mark's \"mark\""), text),
            ["MARK’s “mark”"]
        );
        assert_eq!(
            places(Words::exactly("O'Dell"), "O’Dell and O'DELL"),
            ["O’Dell", "O'DELL"]
        );
        assert_eq!(
            places(Words::exactly("J.P."), "J.P. and J.P.s"),
            ["J.P."; 2]
        );
        assert_eq!(places(Words::like("aa"), "aaaa"), ["aa", "aa"]);
        assert_eq!((Words::like("  "), Words::exactly("")), (None, None));
    }

    fn blocks(text: &str) -> Vec<Block> {
        parse(text, From::File).blocks
    }
    const SCENE: &str = "s-INT. GEORGE’S SHED\n\na-George waits for George Martin.\n\nc-GEORGE\nd-Georgette?\n\nc-GEORGE\nd-George.\n";

    #[test]
    fn a_name_changes_except_where_it_is_left_alone() {
        let rename = Rename::new("George", "Bob").unwrap();
        let mut lines = blocks(SCENE);
        let hits = in_scene(&rename.words, "s", &lines);
        assert_eq!(hits.len(), 6);
        assert_eq!(hits[3].speech, "Georgette?");
        let except = [hits[2].place.clone(), hits[4].place.clone()];
        let moved = rename.in_blocks("s", &mut lines, &except);
        let now: Vec<&str> = lines.iter().map(|block| block.text.as_str()).collect();
        let right = [
            "INT. BOB’S SHED",
            "Bob waits for George Martin.",
            "BOB",
            "Georgette?",
            "GEORGE",
            "Bob.",
        ];
        assert_eq!(now, right);
        assert_eq!(moved.count(), 4);
        assert_eq!(moved.new, right.join("\n"));
    }

    #[test]
    fn a_note_stays_with_its_words() {
        let follow = |words: &str, before: &str| {
            let moved =
                Rename::new("George", "Bob")
                    .unwrap()
                    .in_blocks("s", &mut blocks(SCENE), &[]);
            let spot = Spot {
                words: words.into(),
                before: before.into(),
            };
            moved.follow(&spot).map(|spot| (spot.words, spot.before))
        };
        let now = |words: &str, before: &str| Some((words.to_string(), before.to_string()));
        assert_eq!(
            follow("waits for George", "george "),
            now("waits for Bob", "INT. BOB’S SHED\nBob ")
        );
        assert_eq!(
            follow("GEORGE\nGeorge.", "\n"),
            now("BOB\nBob.", "ob waits for Bob Martin.\nBOB\nGeorgette?\n")
        );
        // Half of a name
        assert_eq!(
            follow("orge Mart", "Ge"),
            now("Bob Mart", "INT. BOB’S SHED\nBob waits for ")
        );
        assert_eq!(follow("Ringo", ""), None);
    }

    #[test]
    fn a_file_keeps_everything_the_website_needs() {
        let raw = "---\r\nname: \"George\"\r\ndialogue_name: 'GEORGE'\r\nproject: george\r\ntimeOfDay: \"George\"\r\nGeorge: George\r\nscenes:\r\n  - scene: \"show/george\"\r\n    beat: \"George's vow\"\r\n---\r\n\r\nSee [George](/people/George) at https://x.org/George, George/Paul.\r\n";
        let rename = Rename::new("George", "Bo \"O'B\"").unwrap();
        let (now, count) = rename.in_file("characters", raw);
        assert_eq!(count, 6);
        assert_eq!(
            now,
            "---\r\nname: \"Bo \\\"O'B\\\"\"\r\ndialogue_name: 'BO \"O''B\"'\r\nproject: george\r\ntimeOfDay: \"George\"\r\nGeorge: Bo \"O'B\"\r\nscenes:\r\n  - scene: \"show/george\"\r\n    beat: \"Bo \\\"O'B\\\"'s vow\"\r\n---\r\n\r\nSee [Bo \"O'B\"](/people/George) at https://x.org/George, Bo \"O'B\"/Paul.\r\n"
        );
        assert!(still_reads(raw, &now));
        assert!(!still_reads("---\na: b\n---\n", "---\na: b: c\n---\n"));
        // Only the facts of a scene, and nothing of what a note is about
        let note = "---\nscene: \"s\"\nwords: \"George\"\n---\n\nGeorge!\n";
        let bob = Rename::new("George", "Bob").unwrap();
        assert_eq!(
            bob.in_file("notes", note),
            (note.replace("George!", "Bob!"), 1)
        );
        assert_eq!(
            bob.in_file("scenes", "---\ntitle: George\n---\nGeorge"),
            ("---\ntitle: Bob\n---\nGeorge".into(), 1)
        );
        assert_eq!(bob.in_file("ideas", "---\nGeorge"), ("---\nBob".into(), 1));
        assert_eq!(
            Rename::new("george", "bob")
                .unwrap()
                .in_file("ideas", "george")
                .1,
            0
        );
    }

    #[test]
    fn a_file_is_found_by_what_can_be_read_in_it() {
        let text = |kind, raw: &str| Text {
            kind,
            id: "show/x".into(),
            raw: raw.into(),
        };
        let find = |words: &str, text: &Text| {
            let found = in_text(&Words::like(words).unwrap(), text)?;
            Some((
                found.line.clone(),
                around(&found.line, &found.at).1,
                found.count,
            ))
        };
        let thread = text(
            "threads",
            "---\ntitle: \"The Ladder\"\nscenes:\n  - scene: \"show/s1-ladder\"\n    note: \"His ladder\"\n---\n\n- **Ladder** and [it](/ladder)\n",
        );
        assert_eq!(
            find("ladder", &thread),
            Some(("The Ladder".into(), "Ladder".into(), 3))
        );
        assert_eq!(find("show", &thread), None);
        let note = text(
            "notes",
            "---\nscene: \"s\"\nwords: \"the dog\"\n---\n\nWhy?\n",
        );
        assert_eq!(find("dog", &note), None);
        let long = "All of the words that stand before the dog are cut";
        let at = Words::like("dog").unwrap().find(long).remove(0);
        assert_eq!(around(long, &at).0, "…that stand before the ");
    }
}
