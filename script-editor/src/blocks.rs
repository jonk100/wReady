//! Turns the text of a scene file into screenplay blocks and back.
//!
//! Lines nobody touched are written back exactly as they were, so editing one line of a
//! scene changes only that line in the file. The rules match the website's, in
//! `src/plugins/remark-screenplay.ts` and `src/utils/script/blocks.ts`.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Scene,
    Action,
    Character,
    Parenthetical,
    Dialogue,
    Transition,
    ActBreak,
}

impl Kind {
    fn code(self) -> &'static str {
        match self {
            Kind::Scene => "s-",
            Kind::Action => "a-",
            Kind::Character => "c-",
            Kind::Parenthetical => "p-",
            Kind::Dialogue => "d-",
            Kind::Transition => "t-",
            Kind::ActBreak => "ab-",
        }
    }

    fn from_code(code: &str) -> Kind {
        match code.to_lowercase().as_str() {
            "s" | "scene" => Kind::Scene,
            "c" | "character" => Kind::Character,
            "p" | "parenthetical" => Kind::Parenthetical,
            "d" | "dialogue" => Kind::Dialogue,
            "t" | "transition" => Kind::Transition,
            "ab" | "act-break" => Kind::ActBreak,
            _ => Kind::Action,
        }
    }

    /// Part of a speech, written straight under the line before it.
    pub fn in_speech(self) -> bool {
        matches!(self, Kind::Parenthetical | Kind::Dialogue)
    }
}

/// How a line looked in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    line: String,
    kind: Kind,
    text: String,
    /// Blank lines above it.
    gap: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub kind: Kind,
    pub text: String,
    /// None for a line that was never in the file.
    pub source: Option<Source>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneText {
    pub blocks: Vec<Block>,
    /// Whatever follows the last block: usually one newline.
    pub tail: String,
}

/// Where the text comes from decides what a blank line means.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// In scene files a speech carries on over blank lines.
    File,
    /// In text from other programs a blank line ends a speech.
    Paste,
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the patterns in this file are valid")
}

static CODED_LINE: LazyLock<Regex> = LazyLock::new(|| {
    regex(
        r"(?i)^(scene|action|character|dialogue|parenthetical|transition|act-break|ab|s|a|c|d|p|t)-\s*(.+)$",
    )
});
static SCENE_HEADING: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)^(int\.?/ext\.?|int|ext)\b"));
static CHARACTER_NAME: LazyLock<Regex> = LazyLock::new(|| regex(r"^[A-Z0-9 .,'()\-/&]+$"));
static HEADING_PLACE: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i)^(int\.?/ext|int|ext)"));
static HEADING_TIME: LazyLock<Regex> =
    LazyLock::new(|| regex(r"(?i)[-–—]\s*(MOMENTS LATER|DAY|NIGHT|DAWN|DUSK|CONTINUOUS|LATER)\b"));
static FRONTMATTER: LazyLock<Regex> = LazyLock::new(|| regex(r"^---\n(?s:.*?)\n---[ \t]*(?:\n|$)"));

/// Parentheticals always carry their brackets.
fn with_brackets(text: &str) -> String {
    let inner = text.trim();
    let inner = inner.strip_prefix('(').unwrap_or(inner);
    let inner = inner.strip_suffix(')').unwrap_or(inner).trim();
    if inner.is_empty() {
        String::new()
    } else {
        format!("({inner})")
    }
}

/// `<` and `{` mean code in MDX, so they are written with a backslash.
fn escape_mdx(text: &str) -> String {
    text.replace('<', r"\<").replace('{', r"\{")
}
fn unescape_mdx(text: &str) -> String {
    text.replace(r"\<", "<").replace(r"\{", "{")
}

fn read_line(line: &str, in_speech: bool) -> (Kind, String) {
    let raw = line.trim();
    let coded = CODED_LINE.captures(raw);
    let kind = if let Some(parts) = &coded {
        Kind::from_code(&parts[1])
    } else if SCENE_HEADING.is_match(raw) {
        Kind::Scene
    } else if CHARACTER_NAME.is_match(raw) && raw.contains(|c: char| c.is_ascii_uppercase()) {
        Kind::Character
    } else if !in_speech {
        Kind::Action
    } else if raw.starts_with('(') && raw.ends_with(')') {
        Kind::Parenthetical
    } else {
        Kind::Dialogue
    };
    let text = unescape_mdx(coded.map_or(raw, |parts| parts.get(2).unwrap().as_str().trim()));
    if kind == Kind::Parenthetical {
        (kind, with_brackets(&text))
    } else {
        (kind, text)
    }
}

pub fn parse(body: &str, from: From) -> SceneText {
    let mut blocks = Vec::new();
    let mut gap = 0;
    let mut in_speech = false;
    let mut used = 0;
    let lines: Vec<&str> = body.split('\n').collect();
    for (index, line) in lines.iter().enumerate() {
        if line.trim().is_empty() {
            gap += 1;
            in_speech &= from == From::File;
            continue;
        }
        let (kind, text) = read_line(line, in_speech);
        in_speech = kind == Kind::Character || kind.in_speech();
        blocks.push(Block {
            kind,
            text: text.clone(),
            source: Some(Source {
                line: line.to_string(),
                kind,
                text,
                gap,
            }),
        });
        gap = 0;
        used = index + 1;
    }
    let tail = if blocks.is_empty() {
        body.to_string()
    } else {
        lines[used..]
            .iter()
            .map(|line| format!("\n{line}"))
            .collect()
    };
    SceneText { blocks, tail }
}

pub fn write(blocks: &[Block], tail: &str) -> String {
    let mut out = String::new();
    for block in blocks {
        let text = block.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let source = block.source.as_ref();
        let untouched = source.filter(|s| s.kind == block.kind && s.text == block.text);
        if text.is_empty() && untouched.is_none() {
            continue;
        }
        let gap = match source {
            Some(source) => source.gap,
            None if block.kind.in_speech() && !out.is_empty() => 0,
            None => 1,
        };
        out.push_str(&"\n".repeat(if out.is_empty() { gap } else { gap + 1 }));
        if let Some(source) = untouched {
            out.push_str(&source.line);
            continue;
        }
        let shown = match block.kind {
            Kind::Parenthetical => with_brackets(&text),
            Kind::Character | Kind::Scene => text.to_uppercase(),
            _ => text,
        };
        out.push_str(block.kind.code());
        out.push_str(&escape_mdx(&shown));
    }
    out + tail
}

/// Splits a scene file into its frontmatter (kept as it is) and its text.
pub fn split_file(raw: &str) -> (&str, &str) {
    raw.split_at(FRONTMATTER.find(raw).map_or(0, |found| found.end()))
}

/// The text of one frontmatter field that fits on its line.
pub fn field(frontmatter: &str, key: &str) -> Option<String> {
    let value = frontmatter
        .lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))?
        .trim();
    if value.starts_with('"') {
        serde_json::from_str(value).ok()
    } else if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        Some(inner.replace("''", "'"))
    } else {
        Some(value.to_string())
    }
}

/// Text the way it is written in frontmatter.
pub fn quoted(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// Replaces the line of a field that is there already. `value` is written as it is.
pub fn set_field(frontmatter: &str, key: &str, value: &str) -> String {
    rename_field(frontmatter, key, key, value)
}

/// Replaces the line of a field that is there already with another field.
fn rename_field(frontmatter: &str, old: &str, key: &str, value: &str) -> String {
    let mut done = false;
    frontmatter
        .split_inclusive('\n')
        .map(|line| {
            if done || !is_field(line, old) {
                return line.to_string();
            }
            done = true;
            format!("{key}: {value}\n")
        })
        .collect()
}

fn is_field(line: &str, key: &str) -> bool {
    line.strip_prefix(key)
        .is_some_and(|rest| rest.starts_with(':'))
}

/// Takes the line of a field away.
pub fn drop_field(frontmatter: &str, key: &str) -> String {
    let lines = frontmatter.split_inclusive('\n');
    lines.filter(|line| !is_field(line, key)).collect()
}

/// Gives a field this value, in the place of any of the fields in `instead`. A field that
/// says the same already keeps its line as it is.
pub fn put_field(frontmatter: &str, key: &str, value: &str, instead: &[&str]) -> String {
    let there = |key: &str| frontmatter.lines().any(|line| is_field(line, key));
    let mut front = frontmatter.to_string();
    if there(key) {
        if field(frontmatter, key) != field(&format!("{key}: {value}"), key) {
            front = set_field(frontmatter, key, value);
        }
    } else if let Some(old) = instead.iter().find(|old| there(old)) {
        front = rename_field(frontmatter, old, key, value);
    } else if let Some(end) = frontmatter.trim_end().rfind("\n---") {
        front.insert_str(end + 1, &format!("{key}: {value}\n"));
    }
    instead
        .iter()
        .fold(front, |front, old| drop_field(&front, old))
}

/// `INT`, `EXT` or `INT/EXT`, and the time of day, as far as a heading says them.
pub fn heading_facts(heading: &str) -> (Option<String>, Option<String>) {
    let place = HEADING_PLACE
        .captures(heading)
        .map(|m| m[1].to_uppercase().replace('.', ""));
    let time = HEADING_TIME.captures(heading).map(|m| m[1].to_uppercase());
    (place, time)
}

fn first_heading(body: &str) -> Option<String> {
    let mut blocks = parse(body, From::File).blocks.into_iter();
    blocks
        .find(|block| block.kind == Kind::Scene)
        .map(|block| block.text)
}

/// When a scene's first heading changes, the frontmatter that repeats it (`heading`,
/// `intOrExt`, `timeOfDay`) follows. A `heading` that was already different on purpose is
/// left alone.
pub fn sync_heading(frontmatter: &str, old_body: &str, new_body: &str) -> String {
    let same = || frontmatter.to_string();
    let (Some(before), Some(after)) = (first_heading(old_body), first_heading(new_body)) else {
        return same();
    };
    let current = field(frontmatter, "heading").unwrap_or_default();
    if before == after || current.to_uppercase() != before.to_uppercase() {
        return same();
    }
    let mut result = set_field(frontmatter, "heading", &quoted(&after));
    let (place, time) = heading_facts(&after);
    for (key, value) in [("intOrExt", place), ("timeOfDay", time)] {
        if let Some(value) = value {
            result = set_field(&result, key, &quoted(&value));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(kind: Kind, text: &str) -> Block {
        Block {
            kind,
            text: text.into(),
            source: None,
        }
    }
    fn kinds(body: &str, from: From) -> Vec<Kind> {
        parse(body, from)
            .blocks
            .iter()
            .map(|block| block.kind)
            .collect()
    }

    #[test]
    fn lines_without_codes_read_the_way_the_site_reads_them() {
        use Kind::*;
        let body = "INT. ROOM - DAY\n\nHe waits.\n\nJOHN\n(quietly)\nHello.\n\nStill talking.\n\na-He goes.\n\nGone.\n";
        assert_eq!(
            kinds(body, From::File),
            [
                Scene,
                Action,
                Character,
                Parenthetical,
                Dialogue,
                Dialogue,
                Action,
                Action
            ]
        );
    }

    #[test]
    fn a_blank_line_ends_a_speech_in_pasted_text() {
        use Kind::*;
        assert_eq!(
            kinds("JOHN\nHello.\n\nHe goes.", From::Paste),
            [Character, Dialogue, Action]
        );
    }

    #[test]
    fn new_lines_get_codes_capitals_brackets_and_spacing() {
        let blocks = [
            new(Kind::Scene, "int. shed - day"),
            new(Kind::Character, "ringo"),
            new(Kind::Parenthetical, "flat"),
            new(Kind::Dialogue, "I <3 {drums}."),
            new(Kind::Action, ""),
            new(Kind::Transition, "CUT TO:"),
        ];
        let body = write(&blocks, "\n");
        assert_eq!(
            body,
            "\ns-INT. SHED - DAY\n\nc-RINGO\np-(flat)\nd-I \\<3 \\{drums}.\n\nt-CUT TO:\n"
        );
        assert_eq!(parse(&body, From::File).blocks[3].text, "I <3 {drums}.");
    }

    #[test]
    fn untouched_lines_stay_as_they_were() {
        let body = "\n\ns-Int. shed\n\n\na-  Odd   spacing. \nd-One\n\n";
        let mut text = parse(body, From::File);
        assert_eq!(write(&text.blocks, &text.tail), body);
        text.blocks[2].text = "Two".into();
        assert_eq!(write(&text.blocks, &text.tail), body.replace("One", "Two"));
    }

    #[test]
    fn the_frontmatter_heading_follows_unless_it_was_different_on_purpose() {
        let fm = "---\nheading: \"INT. SHED - DAY\"\nintOrExt: \"INT\"\ntimeOfDay: \"DAY\"\n---\n";
        assert_eq!(
            sync_heading(fm, "s-INT. SHED - DAY", "s-EXT. FIELD - NIGHT (1966)"),
            "---\nheading: \"EXT. FIELD - NIGHT (1966)\"\nintOrExt: \"EXT\"\ntimeOfDay: \"NIGHT\"\n---\n"
        );
        assert_eq!(
            sync_heading(fm, "s-INT. BARN - DAY", "s-EXT. FIELD - NIGHT"),
            fm
        );
        assert_eq!(
            sync_heading(fm, "s-INT. SHED - DAY", "s-INT. SHED - DAY"),
            fm
        );
    }

    #[test]
    fn fields_are_read_with_any_quotes() {
        let fm = "---\na: \"It's \\\"x\\\"\"\nb: 'Paul''s'\nc: plain\n---\n";
        assert_eq!(field(fm, "a").unwrap(), "It's \"x\"");
        assert_eq!(field(fm, "b").unwrap(), "Paul's");
        assert_eq!(field(fm, "c").unwrap(), "plain");
        assert_eq!(field(fm, "d"), None);
    }
}
