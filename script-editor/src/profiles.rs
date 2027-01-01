//! Reads the profile of a character or a location, and adds things to it.
//!
//! A profile has facts at the top, such as an age, and sections of text below them. Only the
//! lines that change are written. After a change to a fact the file is read again first, and
//! is only used when it says exactly what was meant.

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::blocks::{quoted, split_file};
use crate::threads::facts;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    Character,
    Location,
}
impl Sort {
    pub const ALL: [Sort; 2] = [Sort::Character, Sort::Location];

    /// The folder in a script, and in the backups.
    pub fn folder(self) -> &'static str {
        match self {
            Sort::Character => "characters",
            Sort::Location => "locations",
        }
    }
    pub fn plural(self) -> &'static str {
        match self {
            Sort::Character => "Characters",
            Sort::Location => "Locations",
        }
    }
    pub fn one(self) -> &'static str {
        match self {
            Sort::Character => "character",
            Sort::Location => "location",
        }
    }
    /// The facts a form can fill in.
    pub fn details(self) -> &'static [Detail] {
        match self {
            Sort::Character => &CHARACTER,
            Sort::Location => &LOCATION,
        }
    }
    pub fn detail(self, key: &str) -> Option<&'static Detail> {
        self.details().iter().find(|detail| detail.key == key)
    }
}

/// One fact at the top of a profile.
#[derive(Debug, PartialEq)]
pub struct Detail {
    pub key: &'static str,
    pub name: &'static str,
    pub input: Input,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Input {
    Line,
    Text,
    /// The names above their lines in the script, with commas between them.
    Cues,
    Age,
    /// What the file says, and how it is shown.
    Choice(&'static [(&'static str, &'static str)]),
}

const fn detail(key: &'static str, name: &'static str, input: Input) -> Detail {
    Detail { key, name, input }
}
static CHARACTER: [Detail; 7] = [
    detail("age", "Age", Input::Age),
    detail("occupation", "Occupation", Input::Line),
    detail("role", "Role in the story", Input::Line),
    detail("description", "Description", Input::Text),
    detail(
        "character_type",
        "Real or invented",
        Input::Choice(&[
            ("fictional", "Invented"),
            ("historical_figure", "A real person"),
            ("composite", "Several real people in one"),
        ]),
    ),
    detail("dialogue_name", "Name above their lines", Input::Cues),
    detail("name", "Full name", Input::Line),
];
static LOCATION: [Detail; 7] = [
    detail("description", "Description", Input::Text),
    detail("mood", "Mood", Input::Line),
    detail(
        "type",
        "Inside or outside",
        Input::Choice(&[
            ("interior", "Inside"),
            ("exterior", "Outside"),
            ("misc", "Something else"),
        ]),
    ),
    detail("visual_notes", "What we see", Input::Text),
    detail("practical_notes", "For the shoot", Input::Text),
    detail("realWorldRef", "Real place", Input::Line),
    detail("name", "Name", Input::Line),
];

/// The ages of a character whose file has one for each act.
pub const ACTS: [(&str, &str); 3] = [("act_1", "Act 1"), ("act_2", "Act 2"), ("act_3", "Act 3")];
const OLDEST: u64 = 150;

pub type Facts = BTreeMap<String, Value>;

#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub sort: Sort,
    pub id: String,
    pub name: String,
    pub facts: Facts,
    /// The text before the first heading comes first, without a title.
    pub sections: Vec<Section>,
    /// The lines only another device's version has, when there are two.
    pub other: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub title: String,
    pub text: String,
    /// The line of the heading, if there is one, and the lines of the text.
    head: Option<usize>,
    first: usize,
    end: usize,
}

/// Something to write in a profile.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Words to remember, and when or to whom they are said.
    Quote { text: String, about: String },
    /// In the section with this title.
    Note { section: String, text: String },
    /// Who it is about, what they are to each other, and more about it.
    Relationship {
        name: String,
        kind: String,
        text: String,
    },
    /// A fact, or nothing to take it away.
    Detail { key: String, value: Option<Value> },
    /// Something without a box of its own.
    Other { label: String, text: String },
    /// A section's text as it was and as it is now.
    Section {
        title: String,
        was: String,
        now: String,
    },
}

/// What a kind of section may be called. New ones get the first name.
const QUOTES: [&str; 3] = ["Quotes", "Sample Dialogue", "Lines"];
pub const NOTES: &str = "Notes";
const RELATIONSHIPS: [&str; 2] = ["Relationships", "Key Relationships"];
const DETAILS: [&str; 1] = ["Details"];

/// Whether notes can go in this section. The others have a form of their own.
pub fn takes_notes(title: &str) -> bool {
    let own = QUOTES.iter().chain(&RELATIONSHIPS).chain(&DETAILS);
    !title.is_empty() && !own.into_iter().any(|name| name.eq_ignore_ascii_case(title))
}

impl Profile {
    /// Reads a file with Unix line endings.
    pub fn read(sort: Sort, id: &str, raw: &str) -> Result<Profile> {
        let known = read_facts(raw)?;
        let name = known.get("name").and_then(Value::as_str);
        let name = name.or(id.rsplit('/').next()).unwrap_or(id).to_string();
        let mut sections = sections(&lines_of(split_file(raw).1));
        // The title of the page only says the name again
        if let Some(first) = sections.first_mut().filter(|s| s.title.is_empty()) {
            let rest = first.text.strip_prefix("# ").map(|text| {
                let rest = text.split_once('\n').map_or("", |(_, rest)| rest);
                rest.trim().to_string()
            });
            if let Some(rest) = rest {
                first.text = rest;
            }
        }
        Ok(Profile {
            sort,
            id: id.to_string(),
            name,
            facts: known,
            sections,
            other: None,
        })
    }

    /// The facts that have a box in the form, as they are shown.
    pub fn shown(&self) -> Vec<(&'static Detail, String)> {
        let details = self.sort.details().iter();
        details
            .filter(|detail| detail.key != "name")
            .map(|detail| (detail, self.show(detail)))
            .filter(|(_, text)| !text.is_empty())
            .collect()
    }

    fn show(&self, detail: &Detail) -> String {
        let text = self.text(detail.key);
        match detail.input {
            Input::Age if self.by_act() => {
                let acts = ACTS.iter().filter_map(|(act, name)| {
                    let age = self.age(act);
                    (!age.is_empty()).then(|| format!("{age} ({name})"))
                });
                acts.collect::<Vec<_>>().join(", ")
            }
            Input::Choice(choices) => choices
                .iter()
                .find(|(code, _)| *code == text)
                .map_or(text.clone(), |(_, name)| name.to_string()),
            _ => text,
        }
    }

    /// A fact as it is written in a box.
    pub fn text(&self, key: &str) -> String {
        fn plain(value: &Value) -> String {
            match value {
                Value::String(text) => text.trim().to_string(),
                Value::Number(number) => number.to_string(),
                Value::Array(all) => all.iter().map(plain).collect::<Vec<_>>().join(", "),
                _ => String::new(),
            }
        }
        self.facts.get(key).map(plain).unwrap_or_default()
    }

    /// Whether the file has an age for each act.
    pub fn by_act(&self) -> bool {
        self.facts.get("age").is_some_and(Value::is_object)
    }
    pub fn age(&self, act: &str) -> String {
        let age = self.facts.get("age").and_then(|age| age.get(act));
        age.filter(|age| !age.is_null())
            .map(Value::to_string)
            .unwrap_or_default()
    }

    /// The parts with things they say, and then the parts about how they talk.
    pub fn voice(&self) -> Vec<&Section> {
        let quotes = |s: &&Section| is(&s.title, &QUOTES);
        let manner = |s: &&Section| {
            let title = s.title.to_lowercase();
            !quotes(s)
                && ["voice", "dialogue", "speech"]
                    .iter()
                    .any(|w| title.contains(w))
        };
        let all = self.sections.iter().filter(quotes);
        let all = all.chain(self.sections.iter().filter(manner));
        all.filter(|section| !section.text.trim().is_empty())
            .collect()
    }

    /// What this character is to another one, if the file says so.
    pub fn relation(&self, name: &str) -> Option<String> {
        let own = self
            .sections
            .iter()
            .filter(|s| is(&s.title, &RELATIONSHIPS));
        let mut heads = own.flat_map(|s| s.text.lines().filter_map(|l| l.strip_prefix("### ")));
        heads.find_map(|head| related(head, name))
    }
}

pub fn read_facts(raw: &str) -> Result<Facts> {
    let front = facts(raw);
    ensure!(
        !front.trim().is_empty(),
        "the profile has no facts at the top"
    );
    serde_saphyr::from_str(front).map_err(|_| anyhow::anyhow!("the profile can't be read"))
}

/* ── Checking what was typed ── */

fn in_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// An age, or nothing for an empty box. The error is for Jon to read.
fn age(text: &str) -> Result<Option<u64>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    match text.parse::<u64>() {
        Ok(age) if age <= OLDEST => Ok(Some(age)),
        Ok(_) => Err(format!("An age can't be more than {OLDEST}.")),
        Err(_) => Err(format!(
            "“{text}” isn't an age. Write a whole number, such as 46."
        )),
    }
}

/// Turns what was typed for a fact into what the file says. Ages by act come in three boxes.
pub fn check(detail: &Detail, typed: &[String]) -> Result<Option<Value>, String> {
    let text = in_one_line(typed.first().map_or("", String::as_str));
    if detail.key == "name" && text.is_empty() {
        return Err("A name is needed.".into());
    }
    if let (Input::Age, true) = (detail.input, typed.len() > 1) {
        let mut ages = serde_json::Map::new();
        for ((act, name), text) in ACTS.iter().zip(typed) {
            if let Some(age) = age(text).map_err(|error| format!("{name}: {error}"))? {
                ages.insert(act.to_string(), age.into());
            }
        }
        return Ok((!ages.is_empty()).then_some(Value::Object(ages)));
    }
    if text.is_empty() {
        return Ok(None);
    }
    Ok(match detail.input {
        Input::Age => age(&text)?.map(Value::from),
        Input::Cues => {
            let names = text.split(',').map(|name| name.trim().to_uppercase());
            let names: Vec<String> = names.filter(|name| !name.is_empty()).collect();
            match names.as_slice() {
                [] => None,
                [name] => Some(json!(name)),
                names => Some(json!(names)),
            }
        }
        Input::Choice(choices) if !choices.iter().any(|(code, _)| *code == text) => {
            return Err("Choose one from the list.".into());
        }
        _ => Some(json!(text)),
    })
}

/* ── Facts ── */

/// The lines of a fact in the top part: its own line and the ones that belong to it.
fn fact_lines(front: &[String], key: &str) -> Option<(usize, usize)> {
    let own = |line: &String| {
        line.strip_prefix(key)
            .is_some_and(|rest| rest.starts_with(':'))
    };
    let first = front.iter().position(own)?;
    let belongs = |line: &String| {
        line.trim().is_empty() || line.starts_with([' ', '\t']) || line.starts_with("- ")
    };
    let rest = front[first + 1..].iter().take_while(|line| belongs(line));
    let mut end = first + 1 + rest.count();
    while front[end - 1].trim().is_empty() {
        end -= 1;
    }
    Some((first, end))
}

/// The file with another value for one of the facts at the top, or without it.
pub fn set_fact(raw: &str, key: &str, value: Option<&Value>) -> Result<String> {
    let (front, body) = split_file(raw);
    let mut lines = lines_of(front);
    let place = fact_lines(&lines, key);
    let written = match value {
        None => Vec::new(),
        Some(Value::Object(ages)) => {
            let old = place.map_or(&[][..], |(first, end)| &lines[first..end]);
            let mut written = vec![format!("{key}:")];
            for (act, _) in ACTS {
                let Some(age) = ages.get(act) else {
                    continue;
                };
                // The year behind an age stays
                let old = old.iter().find(|line| line.trim().starts_with(act));
                let remark = old.and_then(|line| {
                    let before = line[..line.find('#')?].trim_end().len();
                    Some(&line[before..])
                });
                written.push(format!("  {act}: {age}{}", remark.unwrap_or_default()));
            }
            written
        }
        Some(Value::String(text)) => vec![format!("{key}: {}", quoted(text))],
        Some(value) => vec![format!("{key}: {value}")],
    };
    let (first, end) = match place {
        Some(place) => place,
        None => {
            let close = lines.iter().rposition(|line| line.trim_end() == "---");
            let mut at = close.context("the file has no facts at the top")?;
            while lines[at - 1].trim().is_empty() {
                at -= 1;
            }
            (at, at)
        }
    };
    lines.splice(first..end, written);
    let next = lines.join("\n") + body;

    let mut meant = read_facts(raw)?;
    match value {
        Some(value) => meant.insert(key.to_string(), value.clone()),
        None => meant.remove(key),
    };
    ensure!(
        read_facts(&next).is_ok_and(|now| now == meant),
        "the file is laid out in a way wReady can't change"
    );
    Ok(next)
}

/* ── Sections ── */

fn lines_of(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_string).collect()
}

fn is(title: &str, names: &[&str]) -> bool {
    names.iter().any(|name| name.eq_ignore_ascii_case(title))
}

/// Nothing to read: an empty line, or a line drawn across the page.
fn blank(line: &str) -> bool {
    line.trim().is_empty() || line.trim() == "---"
}

fn sections(lines: &[String]) -> Vec<Section> {
    let mut heads = vec![None];
    let mut code = false;
    for (at, line) in lines.iter().enumerate() {
        if line.starts_with("```") || line.starts_with("~~~") {
            code = !code;
        }
        if !code && line.starts_with("## ") {
            heads.push(Some(at));
        }
    }
    let ends = heads[1..].iter().map(|head| head.unwrap_or_default());
    let ends: Vec<usize> = ends.chain([lines.len()]).collect();
    let all = heads.into_iter().zip(ends).map(|(head, end)| {
        let start = head.map_or(0, |head| head + 1);
        let mut text = lines[start..end].iter();
        let end = start
            + text
                .rposition(|line| !blank(line))
                .map_or(0, |last| last + 1);
        let gap = lines[start..end].iter().take_while(|line| blank(line));
        let first = start + gap.count();
        Section {
            title: head
                .map(|head| lines[head][3..].trim().trim_end_matches('#').trim().into())
                .unwrap_or_default(),
            text: lines[first..end].join("\n"),
            head,
            first,
            end,
        }
    });
    all.collect()
}

/// Keeps typed text from being taken for code, a heading or a line across the page.
fn plain(line: &str) -> String {
    let line = no_code(line.trim());
    let ruled = !line.is_empty()
        && line
            .chars()
            .all(|c| matches!(c, '-' | '=' | '_' | '*' | ' '));
    if ruled
        || ["#", "```", "~~~"]
            .iter()
            .any(|start| line.starts_with(start))
    {
        format!("\\{line}")
    } else {
        line
    }
}

/// `<` and `{` can mean code, so they get a backslash unless they have one.
fn no_code(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if matches!(c, '<' | '{') && !out.ends_with('\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn in_list(line: &str) -> bool {
    line.starts_with("- ") || line.starts_with("* ")
}

/// Text as lines, without empty ones around it.
fn paragraph(text: &str) -> Vec<String> {
    text.trim().lines().map(plain).collect()
}

/// Text as one point of a list. Text that is a list already stays as it is.
fn point(text: &str) -> Vec<String> {
    let lines = paragraph(text);
    if lines.first().is_some_and(|line| in_list(line)) {
        return lines;
    }
    let lines = lines.into_iter().enumerate();
    lines
        .map(|(at, line)| match (at, line.as_str()) {
            (0, line) => format!("- {line}"),
            (_, "") => String::new(),
            (_, line) => format!("  {line}"),
        })
        .collect()
}

/// Puts lines after what is there, up to `end`, with an empty line between where it is needed.
fn put(lines: &mut Vec<String>, end: usize, mut new: Vec<String>) {
    let last = end.checked_sub(1).map(|at| lines[at].clone());
    let list = |line: &String| in_list(line) || line.starts_with("  ");
    let goes_on = last.as_ref().is_some_and(list) && new.first().is_some_and(|l| in_list(l));
    if !goes_on {
        new.insert(0, String::new());
    }
    if lines.get(end).is_none_or(|next| !next.trim().is_empty()) {
        new.push(String::new());
    }
    lines.splice(end..end, new);
}

/// Adds lines to the section with one of these names, or to a new one at the end.
fn add(lines: &mut Vec<String>, names: &[&str], new: Vec<String>) {
    let all = sections(lines);
    match all.iter().find(|section| is(&section.title, names)) {
        Some(section) => put(lines, section.end, new),
        None => {
            let end = lines.iter().rposition(|line| !line.trim().is_empty());
            let title = [format!("## {}", names[0]), String::new()];
            let new = title.into_iter().chain(new).collect();
            put(lines, end.map_or(0, |end| end + 1), new);
        }
    }
}

/// What a heading such as `Bob (his brother)` says about this person.
fn related(head: &str, name: &str) -> Option<String> {
    // The name can have brackets of its own
    let kind = head.trim().strip_prefix(name)?.trim();
    if kind.is_empty() {
        return Some(String::new());
    }
    let kind = kind.strip_prefix('(')?.strip_suffix(')')?;
    Some(kind.trim().to_string())
}

fn relationship(lines: &mut Vec<String>, name: &str, kind: &str, text: &str) {
    let kind = no_code(&in_one_line(kind));
    let kind = kind.trim_start_matches('(').trim_end_matches(')').trim();
    let head = match kind {
        "" => format!("### {name}"),
        kind => format!("### {name} ({kind})"),
    };
    let more = paragraph(text);
    let all = sections(lines);
    let own = all.iter().find(|s| is(&s.title, &RELATIONSHIPS));
    let known = own.and_then(|section| {
        let range = section.first..section.end;
        let known = |at: &usize| {
            let line = lines[*at].strip_prefix("### ");
            line.is_some_and(|line| related(line, name).is_some())
        };
        let at = range.clone().find(known)?;
        let next = (at + 1..section.end).find(|at| lines[*at].starts_with("### "));
        let end = next.unwrap_or(section.end);
        let last = lines[at..end].iter().rposition(|line| !blank(line));
        Some((at, at + last.unwrap_or(0) + 1))
    });
    match known {
        Some((at, end)) => {
            lines[at] = head;
            if !more.is_empty() {
                put(lines, end, more);
            }
        }
        None => {
            let mut new = vec![head];
            if !more.is_empty() {
                new.push(String::new());
                new.extend(more);
            }
            add(lines, &RELATIONSHIPS, new);
        }
    }
}

fn other(lines: &mut Vec<String>, label: &str, text: &str) {
    let label = no_code(in_one_line(label).trim_end_matches(':'));
    let start = format!("- **{label}:**");
    let line = format!("{start} {}", no_code(&in_one_line(text)));
    let all = sections(lines);
    let own = all.iter().find(|section| is(&section.title, &DETAILS));
    let known = own.and_then(|section| {
        let start = start.to_lowercase();
        (section.first..section.end).find(|at| lines[*at].to_lowercase().starts_with(&start))
    });
    match known {
        Some(at) => lines[at] = line,
        None => add(lines, &DETAILS, vec![line]),
    }
}

fn rewrite(lines: &mut Vec<String>, title: &str, was: &str, now: &str) -> Result<()> {
    let all = sections(lines);
    let section = all.iter().find(|section| {
        // The page's title isn't in the form
        section.title == title
            && (section.text == was || title.is_empty() && section.text.ends_with(was))
    });
    let section = section.context("this part was changed somewhere else in the meantime")?;
    let first = if title.is_empty() && section.text != was {
        section.end - was.lines().count()
    } else {
        section.first
    };
    let now = now.trim();
    if was.is_empty() {
        put(lines, section.end, lines_of(now));
        return Ok(());
    }
    if !now.is_empty() {
        lines.splice(first..section.end, lines_of(now));
        return Ok(());
    }
    // Nothing left: the heading goes too, with the empty lines after it
    let first = section.head.unwrap_or(first);
    let after = lines[section.end..].iter();
    let after = after.take_while(|line| line.trim().is_empty()).count();
    lines.drain(first..section.end + after);
    if lines.last().is_none_or(|line| !line.is_empty()) {
        lines.push(String::new());
    }
    Ok(())
}

/// The file of a profile with one change made to it. In an `mdx` file, code signs in the
/// text of a whole section are made safe as well.
pub fn edit(raw: &str, change: &Change, mdx: bool) -> Result<String> {
    if let Change::Detail { key, value } = change {
        return set_fact(raw, key, value.as_ref());
    }
    let (front, body) = split_file(raw);
    let mut lines = lines_of(body);
    match change {
        Change::Quote { text, about } => {
            let text = no_code(&in_one_line(text));
            let text = text.trim_matches(|c| matches!(c, '"' | '“' | '”')).trim();
            ensure!(!text.is_empty(), "there is nothing in it yet");
            let about = no_code(&in_one_line(about));
            let about = about.trim_start_matches('(').trim_end_matches(')');
            let about = match about {
                "" => String::new(),
                about => format!(" ({about})"),
            };
            add(&mut lines, &QUOTES, vec![format!("- \"{text}\"{about}")]);
        }
        Change::Note { section, text } => {
            ensure!(!text.trim().is_empty(), "there is nothing in it yet");
            let new = if section == NOTES {
                point(text)
            } else {
                paragraph(text)
            };
            add(&mut lines, &[section], new);
        }
        Change::Relationship { name, kind, text } => relationship(&mut lines, name, kind, text),
        Change::Other { label, text } => {
            if label.trim().is_empty() || text.trim().is_empty() {
                bail!("there is nothing in it yet");
            }
            other(&mut lines, label, text);
        }
        Change::Section { title, was, now } => {
            let now = if mdx { no_code(now) } else { now.clone() };
            rewrite(&mut lines, title, was, &now)?;
        }
        Change::Detail { .. } => {}
    }
    let line_end = if front.ends_with('\n') { "" } else { "\n" };
    Ok(format!("{front}{line_end}{}", lines.join("\n")))
}

/// Where a change can be seen in the profile.
pub fn section_of(change: &Change, profile: &Profile) -> Option<String> {
    let names: Vec<&str> = match change {
        Change::Quote { .. } => QUOTES.to_vec(),
        Change::Note { section, .. } => vec![section],
        Change::Relationship { .. } => RELATIONSHIPS.to_vec(),
        Change::Other { .. } => DETAILS.to_vec(),
        Change::Section { title, .. } => vec![title],
        Change::Detail { .. } => return None,
    };
    let own = profile.sections.iter().find(|s| is(&s.title, &names));
    Some(own.map_or(names[0], |section| &section.title).to_string())
}

/// A name from the script as a name in a profile: `BIG LOU` is `Big Lou`.
pub fn as_name(cue: &str) -> String {
    let words = cue.split_whitespace().map(|word| {
        let mut letters = word.chars();
        let first = letters.next().map(|c| c.to_uppercase().to_string());
        first.unwrap_or_default() + &letters.as_str().to_lowercase()
    });
    words.collect::<Vec<_>>().join(" ")
}

/// The file of a new profile.
pub fn create(project: &str, name: &str) -> String {
    format!(
        "---\nname: {}\nproject: {}\n---\n",
        quoted(name),
        quoted(project)
    )
}

/* ── Showing the text ── */

/// A part of a section to show.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Head(Vec<Words>),
    Point(Vec<Words>),
    Text(Vec<Words>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Words {
    pub text: String,
    pub bold: bool,
}

pub fn pieces(text: &str) -> Vec<Piece> {
    let mut found: Vec<(char, String)> = Vec::new();
    let mut ended = true;
    for line in text.lines() {
        let line = line.trim();
        if blank(line) {
            ended = true;
            continue;
        }
        if let Some(head) = line.strip_prefix('#') {
            found.push(('#', head.trim_start_matches('#').trim().to_string()));
            ended = true;
        } else if in_list(line) {
            found.push(('-', line[2..].trim().to_string()));
            ended = false;
        } else {
            match found.last_mut().filter(|_| !ended) {
                // Bold words at the start of a line begin something new
                Some((_, before)) if !line.starts_with("**") => {
                    before.push(' ');
                    before.push_str(line);
                }
                _ => found.push((' ', line.to_string())),
            }
            ended = false;
        }
    }
    let pieces = found.into_iter().map(|(kind, text)| match kind {
        '#' => Piece::Head(words(&text)),
        '-' => Piece::Point(words(&text)),
        _ => Piece::Text(words(&text)),
    });
    pieces.collect()
}

/// Reads bold words, links and signs with a backslash.
fn words(text: &str) -> Vec<Words> {
    let mut all = vec![Words {
        text: String::new(),
        bold: false,
    }];
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let bold = all.last().is_some_and(|words| words.bold);
        if let Some(after) = rest.strip_prefix('`') {
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix("**") {
            all.push(Words {
                text: String::new(),
                bold: !bold,
            });
            rest = after;
            continue;
        }
        let link = rest.strip_prefix('[').and_then(|link| {
            let (name, link) = link.split_once("](")?;
            Some((name, link.split_once(')')?.1))
        });
        let (shown, after) = match link {
            Some((name, after)) if !name.contains(['[', ']']) => (name, after),
            _ => {
                let sign = rest.strip_prefix('\\').and_then(|r| r.chars().next());
                let start = usize::from(sign.is_some_and(|sign| sign.is_ascii_punctuation()));
                let c = sign.filter(|_| start == 1).unwrap_or(c);
                (
                    &rest[start..start + c.len_utf8()],
                    &rest[start + c.len_utf8()..],
                )
            }
        };
        if let Some(words) = all.last_mut() {
            words.text.push_str(shown);
        }
        rest = after;
    }
    all.retain(|words| !words.text.is_empty());
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: &str = "---\nname: \"Jimmy\"\nproject: \"roofdust\"\n---\n";

    fn quote(text: &str, about: &str) -> Change {
        Change::Quote {
            text: text.into(),
            about: about.into(),
        }
    }
    fn note(section: &str, text: &str) -> Change {
        Change::Note {
            section: section.into(),
            text: text.into(),
        }
    }
    fn relation(name: &str, kind: &str, text: &str) -> Change {
        Change::Relationship {
            name: name.into(),
            kind: kind.into(),
            text: text.into(),
        }
    }
    fn body(raw: &str, changes: &[Change]) -> String {
        let done = changes.iter().fold(raw.to_string(), |raw, change| {
            edit(&raw, change, false).unwrap()
        });
        assert!(done.starts_with(NEW));
        done[NEW.len()..].to_string()
    }
    fn fact(raw: &str, sort: Sort, key: &str, typed: &[&str]) -> Result<String, String> {
        let typed: Vec<String> = typed.iter().map(|text| text.to_string()).collect();
        let change = Change::Detail {
            key: key.into(),
            value: check(sort.detail(key).unwrap(), &typed)?,
        };
        Ok(edit(raw, &change, false).unwrap())
    }

    #[test]
    fn each_thing_goes_to_its_own_section() {
        let changes = [
            quote("“You guys <3 me.”", "to Bob, on the roof"),
            note(NOTES, "Afraid of heights.\n\n# Never says so."),
            relation("Bob", "his brother", "They share a truck."),
            quote("Second", ""),
            note(NOTES, "Another"),
            Change::Other {
                label: "Beer:".into(),
                text: "Genesee".into(),
            },
        ];
        assert_eq!(
            body(NEW, &changes),
            "\n## Quotes\n\n- \"You guys \\<3 me.\" (to Bob, on the roof)\n- \"Second\"\n\n## Notes\n\n- Afraid of heights.\n\n  \\# Never says so.\n- Another\n\n## Relationships\n\n### Bob (his brother)\n\nThey share a truck.\n\n## Details\n\n- **Beer:** Genesee\n"
        );
    }

    #[test]
    fn a_relationship_that_is_there_already_grows() {
        let raw = format!(
            "{NEW}\n# Jimmy\n\n## Key Relationships\n\n### Bob (friend)\n\nOne.\n\n### Bobby\n\nNo.\n\n---\n\n## Later\n\nText.\n"
        );
        assert_eq!(
            body(
                &raw,
                &[
                    relation("Bob", "rival", "Two."),
                    relation("Vince", "", "Three.")
                ]
            ),
            "\n# Jimmy\n\n## Key Relationships\n\n### Bob (rival)\n\nOne.\n\nTwo.\n\n### Bobby\n\nNo.\n\n### Vince\n\nThree.\n\n---\n\n## Later\n\nText.\n"
        );
        let profile = Profile::read(Sort::Character, "roofdust/jimmy", &raw).unwrap();
        assert_eq!(profile.relation("Bob").as_deref(), Some("friend"));
        assert_eq!(profile.relation("Vince"), None);
        assert_eq!(profile.relation(""), None);
        let klaus = "Klaus (Clive's Persona)";
        assert_eq!(related(klaus, klaus).as_deref(), Some(""));
        let friend = format!("{klaus} (a friend)");
        assert_eq!(related(&friend, klaus).as_deref(), Some("a friend"));
    }

    #[test]
    fn only_an_age_is_an_age() {
        let character = Sort::Character;
        let error = fact(NEW, character, "age", &["blue"]).unwrap_err();
        assert_eq!(
            error,
            "“blue” isn't an age. Write a whole number, such as 46."
        );
        for wrong in ["-3", "46.5", "151", "4 6"] {
            assert!(fact(NEW, character, "age", &[wrong]).is_err(), "{wrong}");
        }
        let with = fact(NEW, character, "age", &[" 46 "]).unwrap();
        assert_eq!(
            with,
            "---\nname: \"Jimmy\"\nproject: \"roofdust\"\nage: 46\n---\n"
        );
        assert_eq!(fact(&with, character, "age", &[""]).unwrap(), NEW);
        assert!(fact(NEW, character, "name", &[" "]).is_err());
        assert!(fact(NEW, character, "character_type", &["blue"]).is_err());
    }

    #[test]
    fn ages_by_act_keep_their_years() {
        let raw = "---\nage:\n  act_1: 25  # 1965\n  act_2: 29  # 1969\nname: John # him\n---\n";
        let now = fact(raw, Sort::Character, "age", &["26", "29", "30"]).unwrap();
        assert_eq!(
            now,
            "---\nage:\n  act_1: 26  # 1965\n  act_2: 29  # 1969\n  act_3: 30\nname: John # him\n---\n"
        );
        let error = fact(raw, Sort::Character, "age", &["26", "old", ""]).unwrap_err();
        assert!(error.starts_with("Act 2: “old”"));
        let names = fact(raw, Sort::Character, "dialogue_name", &["John, Lennon"]).unwrap();
        assert!(names.contains("dialogue_name: [\"JOHN\",\"LENNON\"]\n---\n"));
    }

    #[test]
    fn a_section_can_be_rewritten_and_emptied() {
        let raw = format!("{NEW}\n# Jimmy\n\nStart.\n\n## A\n\nOne.\n\n## B\n\nTwo.\n");
        let section = |title: &str, was: &str, now: &str| Change::Section {
            title: title.into(),
            was: was.into(),
            now: now.into(),
        };
        assert_eq!(
            body(
                &raw,
                &[section("", "Start.", "Begin.\n"), section("A", "One.", " ")]
            ),
            "\n# Jimmy\n\nBegin.\n\n## B\n\nTwo.\n"
        );
        assert_eq!(
            body(&raw, &[section("B", "Two.", "")]),
            "\n# Jimmy\n\nStart.\n\n## A\n\nOne.\n"
        );
        assert!(edit(&raw, &section("A", "Older.", "x"), false).is_err());
    }

    #[test]
    fn text_is_shown_without_its_signs() {
        let shown =
            pieces("### Bob\n\n- \"A \\<b\"\n  more\n\n**Act 1:** see [this](/x)\n**Act 2:** y\n");
        let words = |text: &str, bold| Words {
            text: text.into(),
            bold,
        };
        assert_eq!(
            shown,
            [
                Piece::Head(vec![words("Bob", false)]),
                Piece::Point(vec![words("\"A <b\" more", false)]),
                Piece::Text(vec![words("Act 1:", true), words(" see this", false)]),
                Piece::Text(vec![words("Act 2:", true), words(" y", false)]),
            ]
        );
    }

    /// Every profile there is can take each kind of change, and nothing else in it changes.
    #[test]
    fn every_real_profile_can_be_added_to() {
        let scripts = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/content/scripts");
        fn files(folder: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                match entry.path() {
                    path if path.is_dir() => files(&path, found),
                    path if path
                        .extension()
                        .is_some_and(|end| end == "md" || end == "mdx") =>
                    {
                        found.push(path);
                    }
                    _ => {}
                }
            }
        }
        let mut seen = 0;
        for script in std::fs::read_dir(scripts).unwrap().flatten() {
            for sort in Sort::ALL {
                let mut found = Vec::new();
                files(&script.path().join(sort.folder()), &mut found);
                for path in found {
                    let raw = std::fs::read_to_string(&path)
                        .unwrap()
                        .replace("\r\n", "\n");
                    let profile = Profile::read(sort, "x", &raw).unwrap();
                    let mut changes = vec![
                        quote("Q", ""),
                        note(NOTES, "N"),
                        relation("Nobody", "none", "R"),
                    ];
                    for section in profile.sections.iter().filter(|s| takes_notes(&s.title)) {
                        changes.push(note(&section.title, "N"));
                    }
                    for change in &changes {
                        let next = edit(&raw, change, false).unwrap();
                        let mut now = next.lines().filter(|line| !line.is_empty());
                        for line in raw.lines().filter(|line| !line.is_empty()) {
                            assert!(now.any(|other| other == line), "{path:?} {change:?}");
                        }
                    }
                    for detail in sort.details() {
                        let typed = match detail.input {
                            Input::Age if profile.by_act() => vec!["1"; 3],
                            Input::Age => vec!["1"],
                            Input::Choice(choices) => vec![choices[0].0],
                            _ => vec!["New: \"text\" # here"],
                        };
                        let next = fact(&raw, sort, detail.key, &typed).unwrap();
                        let next = Profile::read(sort, "x", &next).unwrap();
                        assert_eq!(next.sections, profile.sections);
                    }
                    for section in profile.sections.iter().filter(|s| !s.text.is_empty()) {
                        let change = |was: &str, now: &str| Change::Section {
                            title: section.title.clone(),
                            was: was.into(),
                            now: now.into(),
                        };
                        let next = edit(&raw, &change(&section.text, "New."), false).unwrap();
                        let back = edit(&next, &change("New.", &section.text), false).unwrap();
                        assert_eq!(back, raw, "{path:?} {}", section.title);
                    }
                    seen += 1;
                }
            }
        }
        assert!(seen > 80, "{seen}");
    }
}
