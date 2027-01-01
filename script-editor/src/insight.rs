//! What the panel beside the page says about the place of the cursor: who is speaking and how
//! much, who else speaks in the scene, and which threads run through it.
//!
//! A line here is one speech, as on the website: each time a character's name stands above
//! dialogue counts as one.

use std::collections::{BTreeSet, HashMap};

use serde::{Deserialize, Serialize};

use crate::blocks::{Block, Kind};
use crate::profiles::Profile;

/// A file in a script's `characters` folder.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Person {
    /// `project/band/john-lennon`: its path without the ending.
    #[serde(skip)]
    pub id: String,
    name: String,
    /// How the script writes the name above dialogue, when that isn't clear from the name.
    #[serde(default)]
    dialogue_name: Names,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(untagged)]
enum Names {
    One(String),
    Several(Vec<String>),
    #[default]
    None,
}
impl Names {
    fn list(&self) -> &[String] {
        match self {
            Names::One(name) => std::slice::from_ref(name),
            Names::Several(names) => names,
            Names::None => &[],
        }
    }
}

/// A file in a script's `threads` folder: something that runs through several scenes.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Thread {
    #[serde(skip)]
    pub id: String,
    pub title: String,
    #[serde(default)]
    description: String,
    /// What the thread is meant to lead to.
    #[serde(default)]
    payoff: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    characters: Vec<String>,
    pub scenes: Vec<Moment>,
}

/// What one scene does to a thread.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Moment {
    pub scene: String,
    pub effect: Effect,
    #[serde(default)]
    pub beat: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Setup,
    Opens,
    Advances,
    Closes,
    Reopens,
    Dormant,
}
impl Effect {
    pub const ALL: [Effect; 6] = [
        Effect::Setup,
        Effect::Opens,
        Effect::Advances,
        Effect::Closes,
        Effect::Reopens,
        Effect::Dormant,
    ];

    /// How the thread's file says it.
    pub fn code(self) -> &'static str {
        match self {
            Effect::Setup => "setup",
            Effect::Opens => "opens",
            Effect::Advances => "advances",
            Effect::Closes => "closes",
            Effect::Reopens => "reopens",
            Effect::Dormant => "dormant",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Effect::Setup => "sets up",
            Effect::Opens => "opens",
            Effect::Advances => "advances",
            Effect::Closes => "closes",
            Effect::Reopens => "reopens",
            Effect::Dormant => "rests",
        }
    }
}

/// Something written down: a note on a scene, or an idea that has no place anywhere yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Idea {
    pub id: String,
    pub text: String,
    /// The scene it is a note on.
    pub scene: Option<String>,
    /// The words in the scene it is about. Without them it is about all of it.
    pub spot: Option<Spot>,
}

/// Words in a scene, and what stands right before them, to tell them from the same words
/// elsewhere in it. A line break stands between two lines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub words: String,
    pub before: String,
}
impl Spot {
    /// Whether a scene still has these words.
    pub fn is_in(&self, blocks: &[Block]) -> bool {
        let lines: Vec<&str> = blocks.iter().map(|block| block.text.as_str()).collect();
        let text = lines.join("\n").to_lowercase();
        text.contains(&self.words.to_lowercase())
    }
}

impl Idea {
    /// The day it was written down, which its file is named after.
    pub fn day(&self) -> Option<String> {
        let name = self.id.rsplit('/').next()?;
        let day: jiff::civil::Date = name.get(..10)?.parse().ok()?;
        Some(day.strftime("%-d %B %Y").to_string())
    }
}

/// The characters, threads and ideas of the project, and the files that couldn't be read.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Notes {
    pub people: Vec<Person>,
    pub threads: Vec<Thread>,
    /// The profiles of the characters and the locations, by name.
    pub profiles: Vec<Profile>,
    /// The newest first.
    pub ideas: Vec<Idea>,
    /// The notes on scenes, the newest first.
    pub on_scenes: Vec<Idea>,
    pub problems: Vec<String>,
    /// Second versions of files, made when two devices changed the same one.
    pub spares: Vec<String>,
}

/// A scene as the counting needs it. They come in script order.
pub struct SceneLines<'a> {
    pub id: &'a str,
    pub number: u32,
    pub episode: &'a str,
    pub blocks: &'a [Block],
}

/// A scene to go to.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub id: String,
    pub number: u32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Insight {
    pub speaker: Option<Speaker>,
    /// Everyone who speaks in the scene with their lines in it, most first.
    pub voices: Vec<(String, usize)>,
    /// The same people, each with their file if there is one.
    pub cast: Vec<(String, Option<String>)>,
    /// The threads this scene touches.
    pub threads: Vec<ThreadHere>,
    /// The speaker's other threads that are under way.
    pub waiting: Vec<ThreadHere>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Speaker {
    pub name: String,
    /// The character's file, if there is one.
    pub file: Option<String>,
    pub scene: usize,
    pub series: usize,
    /// Lines in each episode, and whether it is this one.
    pub episodes: Vec<(String, usize, bool)>,
    /// Place among everyone who speaks in the series, from the most lines down.
    pub rank: usize,
    pub before: Option<Place>,
    pub after: Option<Place>,
    /// Who speaks in the most scenes with them, with the number of scenes.
    pub company: Vec<(String, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ThreadHere {
    pub id: String,
    pub title: String,
    pub description: String,
    pub payoff: String,
    pub notes: String,
    pub effects: Vec<Effect>,
    /// What this scene does to it.
    pub moments: Vec<Moment>,
    pub before: Option<Place>,
    pub after: Option<Place>,
    /// Some scene closes it.
    pub closes: bool,
    /// Whether this scene has a place in the script, so something can come before it.
    pub placed: bool,
}

/// The name in a cue without what follows it: `JOHN (V.O.)` is `JOHN`.
fn spoken_name(cue: &str) -> String {
    let name = cue.split('(').next().unwrap_or_default();
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}

/// A name without titles after it and without "The": `The Reporter`, `Princess Margaret,
/// Countess of Snowdon`.
fn short_name(name: &str) -> String {
    let name = spoken_name(name.split(',').next().unwrap_or_default());
    match name.strip_prefix("THE ") {
        Some(rest) => rest.to_string(),
        None => name,
    }
}

impl Person {
    fn label(&self) -> String {
        match self.dialogue_name.list().first() {
            Some(name) => spoken_name(name),
            None => short_name(&self.name),
        }
    }
}

/// Who a cue belongs to. The name must be the character's dialogue name or full name, or
/// else the first or last word of the name of only one character.
fn person<'a>(people: &'a [Person], name: &str) -> Option<&'a Person> {
    let written = |p: &&Person| {
        p.dialogue_name
            .list()
            .iter()
            .any(|n| spoken_name(n) == name)
    };
    let name = name.strip_prefix("THE ").unwrap_or(name);
    let full = |p: &&Person| short_name(&p.name) == name;
    if let Some(person) = people.iter().find(written).or(people.iter().find(full)) {
        return Some(person);
    }
    let mut part = people.iter().filter(|p| {
        let full = short_name(&p.name);
        full.split(' ').next() == Some(name) || full.split(' ').next_back() == Some(name)
    });
    part.next().filter(|_| part.next().is_none())
}

/// Who says the lines of a script. Characters without a file go by the name in the script.
#[derive(Default)]
struct Voices {
    /// The number of each name, as it is written in the script.
    known: HashMap<String, usize>,
    /// The character file, if there is one, and the name to show.
    voices: Vec<(Option<String>, String)>,
}
impl Voices {
    fn number(&mut self, people: &[Person], cue: &str) -> Option<usize> {
        let name = spoken_name(cue);
        if name.is_empty() {
            return None;
        }
        if let Some(number) = self.known.get(&name) {
            return Some(*number);
        }
        let voice = match person(people, &name) {
            Some(person) => (Some(person.id.clone()), person.label()),
            None => (None, name.clone()),
        };
        let number = self.voices.iter().position(|v| *v == voice);
        let number = number.unwrap_or_else(|| {
            self.voices.push(voice);
            self.voices.len() - 1
        });
        self.known.insert(name, number);
        Some(number)
    }
}

/// The names in a cue for several people at once: `BOB AND JIMMY`, `BOB/JIMMY`.
fn together(name: &str) -> Vec<&str> {
    name.split(['/', '&', ','])
        .flat_map(|part| part.split(" AND "))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

/// Who reads what when a script is read aloud.
#[derive(Debug, Default, PartialEq)]
pub struct Parts {
    /// Everyone who speaks with their number of lines, most first.
    pub lines: Vec<(String, usize)>,
    /// Who says the lines under each name, as it is written in the script.
    readers: HashMap<String, Vec<String>>,
}
impl Parts {
    pub fn of<'a>(people: &[Person], cues: impl Iterator<Item = &'a str>) -> Parts {
        let cues: Vec<String> = cues.map(spoken_name).filter(|n| !n.is_empty()).collect();
        let mut voices = Voices::default();
        let mut label = |name: &str| {
            let number = voices.number(people, name)?;
            Some(voices.voices[number].1.clone())
        };
        let mut readers: HashMap<String, Vec<String>> = HashMap::new();
        for name in &cues {
            if readers.contains_key(name) {
                continue;
            }
            // Only when each of them is someone: `SALT AND PEPPER` can be one name
            let known =
                |part: &&str| cues.iter().any(|n| n == part) || person(people, part).is_some();
            let parts = together(name);
            let several =
                parts.len() > 1 && person(people, name).is_none() && parts.iter().all(known);
            let who = if several { parts } else { vec![name.as_str()] };
            let who = who.into_iter().filter_map(&mut label).collect();
            readers.insert(name.clone(), who);
        }
        let mut counts: HashMap<String, usize> = HashMap::new();
        for who in cues.iter().filter_map(|name| readers.get(name)).flatten() {
            *counts.entry(who.clone()).or_default() += 1;
        }
        Parts {
            lines: ranked(counts.into_iter().collect()),
            readers,
        }
    }

    /// Whether one of these people says the lines under a name.
    pub fn is_read_by(&self, cue: &str, people: &[String]) -> bool {
        let readers = self.readers.get(&spoken_name(cue));
        readers.is_some_and(|readers| readers.iter().any(|reader| people.contains(reader)))
    }
}

/// The highest counts first; equal ones by name.
fn ranked(mut counts: Vec<(String, usize)>) -> Vec<(String, usize)> {
    counts.retain(|(_, count)| *count > 0);
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts
}

/// One time that someone speaks.
#[derive(Debug, Clone, PartialEq)]
pub struct Speech {
    /// The line with what they say first. Their name is right above it.
    pub line: usize,
    /// What they say, and what stands in brackets between it.
    pub words: Vec<(Kind, String)>,
    /// Whether the cursor is in it.
    pub here: bool,
}

/// Everything someone says, in the order of the script.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Voice {
    /// Who it is, each with their file if there is one. `BOB AND JIMMY` are two.
    pub people: Vec<(String, Option<String>)>,
    /// The scenes they speak in.
    pub scenes: Vec<(String, Vec<Speech>)>,
    /// The scene and the line of the speech at the cursor, or else the last one before it.
    pub near: Option<(String, usize)>,
}

/// The speeches of a scene, each with the line of the name above it. A name without words
/// under it, such as one that is still being typed, has none.
fn speeches(blocks: &[Block]) -> impl Iterator<Item = (usize, Vec<(Kind, String)>)> {
    let cues = blocks.iter().enumerate();
    cues.filter(|(_, block)| block.kind == Kind::Character)
        .filter_map(|(at, _)| {
            let under = blocks[at + 1..].iter();
            let under = under
                .take_while(|block| matches!(block.kind, Kind::Dialogue | Kind::Parenthetical));
            let words: Vec<_> = under
                .map(|block| (block.kind, block.text.trim().to_string()))
                .collect();
            let says = |(kind, text): &(Kind, String)| *kind == Kind::Dialogue && !text.is_empty();
            words.iter().any(says).then_some((at, words))
        })
}

/// Who says what in all of these scenes.
fn parts_of(scenes: &[SceneLines], people: &[Person]) -> Parts {
    let cues = scenes
        .iter()
        .flat_map(|scene| speeches(scene.blocks).map(|(cue, _)| scene.blocks[cue].text.as_str()));
    Parts::of(people, cues)
}

/// The names of everyone who speaks or has a character file.
pub fn everyone(scenes: &[SceneLines], people: &[Person]) -> Vec<String> {
    let parts = parts_of(scenes, people);
    let speaking = parts.lines.into_iter().map(|(name, _)| name);
    let all: BTreeSet<String> = speaking.chain(people.iter().map(Person::label)).collect();
    all.into_iter().collect()
}

/// Looks up everything someone says. The cursor is on a line of the scene `id`.
pub fn voice(scenes: &[SceneLines], people: &[Person], name: &str, id: &str, line: usize) -> Voice {
    let parts = parts_of(scenes, people);
    let several = parts.readers.get(name).filter(|all| all.len() > 1);
    let who = several.cloned().unwrap_or_else(|| vec![name.to_string()]);
    let here = scenes.iter().position(|scene| scene.id == id);
    let mut near = None;
    let mut found = Vec::new();
    for (index, scene) in scenes.iter().enumerate() {
        let mut own = Vec::new();
        for (cue, words) in speeches(scene.blocks) {
            let readers = parts.readers.get(&spoken_name(&scene.blocks[cue].text));
            if !readers.is_some_and(|all| who.iter().all(|one| all.contains(one))) {
                continue;
            }
            if near.is_none() || here.is_some_and(|here| (index, cue) <= (here, line)) {
                near = Some((scene.id.to_string(), cue + 1));
            }
            own.push(Speech {
                line: cue + 1,
                here: here == Some(index) && (cue..=cue + words.len()).contains(&line),
                words: words.into_iter().filter(|(_, t)| !t.is_empty()).collect(),
            });
        }
        if !own.is_empty() {
            found.push((scene.id.to_string(), own));
        }
    }
    let file = |name: &String| {
        let person = people.iter().find(|person| person.label() == *name);
        person.map(|person| person.id.clone())
    };
    Voice {
        people: who.iter().map(|name| (name.clone(), file(name))).collect(),
        scenes: found,
        near,
    }
}

/// Looks up everything about the line of a scene the cursor is on.
/// `placed` says which episodes count as part of the script.
pub fn look(
    scenes: &[SceneLines],
    notes: &Notes,
    id: &str,
    line: usize,
    placed: impl Fn(&str) -> bool,
) -> Insight {
    let Some(here) = scenes.iter().position(|scene| scene.id == id) else {
        return Insight::default();
    };
    let mut voices = Voices::default();
    // For each scene, who speaks at each cue
    let mut cues: Vec<Vec<(usize, usize)>> = scenes
        .iter()
        .map(|scene| {
            let cues = scene.blocks.iter().enumerate();
            cues.filter(|(_, block)| block.kind == Kind::Character)
                .filter_map(|(at, block)| Some((at, voices.number(&notes.people, &block.text)?)))
                .collect()
        })
        .collect();
    // A name that is still being typed, like "PA", doesn't count until the cursor leaves it,
    // unless it is someone who speaks elsewhere
    if let Some(typed) = cues[here].iter().position(|(at, _)| *at == line) {
        let (_, who) = cues[here][typed];
        if cues.iter().flatten().filter(|(_, w)| *w == who).count() == 1 {
            cues[here].remove(typed);
        }
    }
    let lines = |scene: usize, who: usize| cues[scene].iter().filter(|(_, w)| *w == who).count();
    let total = |who: usize| {
        (0..scenes.len())
            .map(|scene| lines(scene, who))
            .sum::<usize>()
    };
    let named = |count: &dyn Fn(usize) -> usize| {
        let all = voices.voices.iter().enumerate();
        ranked(
            all.map(|(who, (_, name))| (name.clone(), count(who)))
                .collect(),
        )
    };
    let place = |scene: usize| Place {
        id: scenes[scene].id.to_string(),
        number: scenes[scene].number,
    };

    // Nothing comes before or after a scene without a place, except in its own episode
    let own = scenes[here].episode;
    let anywhere = placed(own);
    let near = |scene: &usize| anywhere || scenes[*scene].episode == own;

    // The last name at or above the cursor
    let who = cues[here]
        .iter()
        .rev()
        .find(|(at, _)| *at <= line)
        .map(|(_, who)| *who);

    let speaker = who.map(|who| {
        let mut episodes: Vec<(String, usize, bool)> = Vec::new();
        for (index, scene) in scenes.iter().enumerate() {
            let count = lines(index, who);
            match episodes.last_mut() {
                Some((episode, lines, _)) if episode == scene.episode => *lines += count,
                _ => episodes.push((
                    scene.episode.to_string(),
                    count,
                    scene.episode == scenes[here].episode,
                )),
            }
        }
        let series = total(who);
        let speaks = |scene: &usize| lines(*scene, who) > 0;
        let mut company = named(&|other| {
            let shared = (0..scenes.len()).filter(speaks);
            shared
                .filter(|scene| other != who && lines(*scene, other) > 0)
                .count()
        });
        company.truncate(3);
        Speaker {
            name: voices.voices[who].1.clone(),
            file: voices.voices[who].0.clone(),
            scene: lines(here, who),
            series,
            episodes,
            rank: 1
                + (0..voices.voices.len())
                    .filter(|other| total(*other) > series)
                    .count(),
            before: (0..here).rev().filter(near).find(speaks).map(place),
            after: (here + 1..scenes.len())
                .filter(near)
                .find(speaks)
                .map(place),
            company,
        }
    });

    let numbers: HashMap<&str, usize> = scenes
        .iter()
        .enumerate()
        .map(|(index, scene)| (scene.id, index))
        .collect();
    let file = who.and_then(|who| voices.voices[who].0.as_ref());
    let (mut threads, mut waiting) = (Vec::new(), Vec::new());
    for thread in &notes.threads {
        // Scenes that were deleted don't count
        let mut moments: Vec<(usize, &Moment)> = thread
            .scenes
            .iter()
            .filter_map(|moment| Some((*numbers.get(moment.scene.as_str())?, moment)))
            .collect();
        moments.sort_by_key(|(scene, _)| *scene);
        let touched = moments.iter().map(|(scene, _)| *scene).filter(near);
        let touched: BTreeSet<usize> = touched.collect();
        let now = || {
            moments
                .iter()
                .filter(|(scene, _)| *scene == here)
                .map(|(_, m)| *m)
        };
        let mut effects: Vec<Effect> = Vec::new();
        for moment in now() {
            if !effects.contains(&moment.effect) {
                effects.push(moment.effect);
            }
        }
        let found = ThreadHere {
            id: thread.id.clone(),
            title: thread.title.clone(),
            description: thread.description.clone(),
            payoff: thread.payoff.clone(),
            notes: thread.notes.clone(),
            effects,
            moments: now().cloned().collect(),
            before: touched.range(..here).next_back().copied().map(place),
            after: touched.range(here + 1..).next().copied().map(place),
            closes: moments.iter().any(|(_, m)| m.effect == Effect::Closes),
            placed: anywhere,
        };
        let last = moments
            .iter()
            .rev()
            .find(|(scene, _)| *scene < here && near(scene));
        let open = last.is_some_and(|(_, m)| m.effect != Effect::Closes || found.after.is_some());
        if touched.contains(&here) {
            threads.push(found);
        } else if open && file.is_some_and(|file| thread.characters.contains(file)) {
            waiting.push(found);
        }
    }
    let here_now = named(&|who| lines(here, who));
    let file_of = |name: &String| {
        let voice = voices.voices.iter().find(|(_, other)| other == name);
        (name.clone(), voice.and_then(|(file, _)| file.clone()))
    };
    Insight {
        speaker,
        cast: here_now.iter().map(|(name, _)| file_of(name)).collect(),
        voices: here_now,
        threads,
        waiting,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::{From, parse, split_file};
    use crate::files::Library;

    fn people() -> Vec<Person> {
        [
            ("john-lennon", "{name: John Lennon, dialogue_name: JOHN}"),
            ("cynthia-lennon", "{name: Cynthia Lennon}"),
            ("george-harrison", "{name: George Harrison, dialogue_name: GEORGE}"),
            ("george-martin", "{name: George Martin}"),
            ("glyn-johns", "{name: Glyn Johns}"),
            ("prince-philip", "{name: 'His Royal Highness The Prince Philip, Duke', dialogue_name: [PRINCE PHILIP, PHILLIP]}"),
            ("queen", "{name: Queen Elizabeth II}"),
            ("finchley", "{name: Sir Derek Finchley, dialogue_name: SIR DEREK}"),
        ]
        .map(|(id, yaml)| {
            let mut person: Person = serde_saphyr::from_str(yaml).unwrap();
            person.id = id.into();
            person
        })
        .to_vec()
    }

    #[test]
    fn names_go_to_the_right_character() {
        let people = people();
        let who = |cue: &str| person(&people, &spoken_name(cue)).map(|p| p.id.clone());
        for (cue, id) in [
            ("JOHN", "john-lennon"),
            ("John (V.O.) (CONT’D)", "john-lennon"),
            ("CYNTHIA", "cynthia-lennon"),
            ("GEORGE", "george-harrison"),
            ("GEORGE MARTIN", "george-martin"),
            ("GLYN JOHNS", "glyn-johns"),
            ("PHILIP", "prince-philip"),
            ("PHILLIP (CONT'D)", "prince-philip"),
            ("THE QUEEN", "queen"),
            ("SIR DEREK FINCHLEY", "finchley"),
        ] {
            assert_eq!(who(cue).as_deref(), Some(id), "{cue}");
        }
        // Two Lennons, another Derek, and someone without a file
        for cue in ["LENNON", "DEREK", "WAITRESS", "(V.O.)"] {
            assert_eq!(who(cue), None, "{cue}");
        }
    }

    const THREADS: [&str; 2] = [
        "{title: Doubt, characters: [john-lennon], scenes: [{scene: c, effect: closes}, {scene: a, effect: opens, beat: First, note: Why}, {scene: gone, effect: advances}]}",
        "{title: Song, characters: [john-lennon], scenes: [{scene: b, effect: opens}, {scene: b, effect: advances}]}",
    ];

    fn at(line: usize, id: &str, middle: &str) -> Insight {
        at_with(line, id, middle, |_| true)
    }

    fn at_with(line: usize, id: &str, middle: &str, placed: fn(&str) -> bool) -> Insight {
        let texts = [
            "c-JOHN\nd-One.\nc-GEORGE\nd-Two.\nc-JOHN (CONT'D)\nd-Three.",
            middle,
            "c-GEORGE\nd-Five.\nc-JOHN\nd-Six.",
        ];
        let blocks = texts.map(|text| parse(text, From::File).blocks);
        let scenes = [("a", "episode-1"), ("b", "episode-1"), ("c", "episode-2")];
        let scenes: Vec<SceneLines> = scenes
            .iter()
            .zip(&blocks)
            .zip(1..)
            .map(|(((id, episode), blocks), number)| SceneLines {
                id,
                number,
                episode,
                blocks,
            })
            .collect();
        let threads = THREADS.map(|yaml| {
            let mut thread: Thread = serde_saphyr::from_str(yaml).unwrap();
            thread.id = thread.title.clone();
            thread
        });
        let notes = Notes {
            profiles: Vec::new(),
            on_scenes: Vec::new(),
            ideas: Vec::new(),
            people: people(),
            threads: threads.to_vec(),
            problems: Vec::new(),
            spares: Vec::new(),
        };
        look(&scenes, &notes, id, line, placed)
    }

    #[test]
    fn nothing_comes_before_a_scene_without_a_place() {
        let scene = at_with(3, "c", "a-Rain.", |episode| episode == "episode-1");
        let john = scene.speaker.unwrap();
        // What he says elsewhere still counts for whoever writes this
        assert_eq!((john.scene, john.series), (1, 3));
        assert_eq!((john.before, john.after), (None, None));
        let doubt = &scene.threads[0];
        assert!(doubt.before.is_none() && !doubt.placed);
        assert!(scene.waiting.is_empty());
    }

    #[test]
    fn counts_the_lines_of_whoever_is_speaking() {
        let john = at(5, "a", "a-Rain.").speaker.unwrap();
        assert_eq!(
            (john.name.as_str(), john.scene, john.series, john.rank),
            ("JOHN", 2, 3, 1)
        );
        let episodes = [
            ("episode-1".to_string(), 2, true),
            ("episode-2".to_string(), 1, false),
        ];
        assert_eq!(john.episodes, episodes);
        assert_eq!((john.before, john.after.map(|p| p.number)), (None, Some(3)));
        assert_eq!(john.company, [("GEORGE".to_string(), 2)]);

        let scene = at(3, "a", "a-Rain.");
        assert_eq!(scene.speaker.unwrap().name, "GEORGE");
        assert_eq!(
            scene.voices,
            [("JOHN".to_string(), 2), ("GEORGE".to_string(), 1)]
        );
    }

    #[test]
    fn a_name_that_is_being_typed_waits() {
        let middle = "a-Rain.\nc-GEORGE\nd-Hi.\nc-J";
        assert!(at(0, "b", middle).speaker.is_none());
        let typing = at(3, "b", middle);
        assert_eq!(typing.speaker.unwrap().name, "GEORGE");
        assert_eq!(typing.voices, [("GEORGE".to_string(), 1)]);
        assert_eq!(at(4, "b", middle).speaker.unwrap().name, "J");
        assert_eq!(
            at(3, "b", &(middle.to_string() + "OHN"))
                .speaker
                .unwrap()
                .name,
            "JOHN"
        );
    }

    #[test]
    fn threads_show_where_they_come_from_and_go() {
        let first = at(1, "a", "a-Rain.");
        assert_eq!(first.threads.len(), 1);
        let doubt = &first.threads[0];
        assert_eq!(
            (doubt.title.as_str(), &doubt.effects[..]),
            ("Doubt", &[Effect::Opens][..])
        );
        assert_eq!(
            (
                doubt.moments[0].beat.as_str(),
                doubt.moments[0].note.as_str()
            ),
            ("First", "Why")
        );
        assert_eq!(
            (doubt.before.is_none(), doubt.after.as_ref().unwrap().number),
            (true, 3)
        );
        assert!(first.waiting.is_empty());

        // John's doubt is under way in a scene that doesn't touch it, but only when he speaks
        let middle = at(1, "b", "c-JOHN\nd-Four.");
        assert_eq!(middle.threads[0].effects, [Effect::Opens, Effect::Advances]);
        assert!(!middle.threads[0].closes);
        assert_eq!(middle.waiting[0].title, "Doubt");
        assert!(at(1, "b", "c-GEORGE\nd-Four.").waiting.is_empty());
        // The song was never closed
        assert_eq!(at(3, "c", "a-Rain.").waiting[0].title, "Song");
    }

    #[test]
    fn the_real_notes_can_be_read_and_point_to_scenes() {
        let library = Library::open(concat!(env!("CARGO_MANIFEST_DIR"), "/..").into()).unwrap();
        let project = "her-majestys-displeasure";
        let notes = library.notes(project);
        assert_eq!(notes.problems, Vec::<String>::new());
        assert!(notes.people.len() > 25 && notes.threads.len() > 35);
        let scenes = library.list(project).unwrap();
        for thread in &notes.threads {
            for moment in &thread.scenes {
                assert!(scenes.iter().any(|s| s.id == moment.scene), "{moment:?}");
            }
            for id in &thread.characters {
                assert!(notes.people.iter().any(|p| p.id == *id), "{id}");
            }
        }
        let blocks: Vec<_> = scenes
            .iter()
            .map(|s| parse(split_file(&s.raw).1, From::File).blocks)
            .collect();
        let lines: Vec<SceneLines> = scenes
            .iter()
            .zip(&blocks)
            .map(|(s, blocks)| SceneLines {
                id: &s.id,
                number: s.number,
                episode: &s.episode,
                blocks,
            })
            .collect();
        // Philip goes by three names in the script
        let philip = lines
            .iter()
            .flat_map(|scene| scene.blocks)
            .filter(|block| block.kind == Kind::Character && block.text.contains("PHIL"));
        let mut speakers = lines
            .iter()
            .flat_map(|scene| (0..scene.blocks.len()).map(|line| (scene.id, line)));
        let found = speakers.find_map(|(id, line)| {
            look(&lines, &notes, id, line, |_| true)
                .speaker
                .filter(|s| s.name == "PRINCE PHILIP")
        });
        assert_eq!(found.unwrap().series, philip.count());
    }

    #[test]
    fn everyone_gets_the_lines_they_say_alone_or_together() {
        let people =
            [serde_saphyr::from_str::<Person>("{name: Bob Hill, dialogue_name: BOB}").unwrap()];
        let cues = [
            "BOB",
            "JIMMY (V.O.)",
            "bob & jimmy (CONT'D)",
            "SALT AND PEPPER",
            "BOB HILL",
            "",
        ];
        let parts = Parts::of(&people, cues.into_iter());
        let lines = [("BOB", 3), ("JIMMY", 2), ("SALT AND PEPPER", 1)];
        assert_eq!(parts.lines, lines.map(|(name, n)| (name.to_string(), n)));
        let jimmy = ["JIMMY".to_string()];
        let read: Vec<bool> = cues.iter().map(|c| parts.is_read_by(c, &jimmy)).collect();
        assert_eq!(read, [false, true, true, false, false, false]);
    }

    #[test]
    fn everything_someone_says_is_in_the_order_of_the_script() {
        let people =
            [serde_saphyr::from_str::<Person>("{name: Bob Hill, dialogue_name: BOB}").unwrap()];
        let texts = [
            "c-BOB\nd-One.\n\na-He waits.\n\nc-BOB (V.O.)\np-(low)\nd-Two.\nd-Three.",
            "c-JIMMY\nd-Four.\n\nc-BOB AND JIMMY\nd-Five!\n\nc-BO",
            "c-BOB\nd-Six.",
        ];
        let blocks = texts.map(|text| parse(text, From::File).blocks);
        let scenes: Vec<SceneLines> = ["a", "b", "c"]
            .iter()
            .zip(&blocks)
            .map(|(id, blocks)| SceneLines {
                id,
                number: 1,
                episode: "",
                blocks,
            })
            .collect();
        let said = |name: &str, id: &str, line: usize| {
            let voice = voice(&scenes, &people, name, id, line);
            let scenes = voice.scenes.into_iter().map(|(scene, all)| {
                let all = all.into_iter().map(|speech| {
                    let words: Vec<_> = speech.words.into_iter().map(|(_, text)| text).collect();
                    let here = if speech.here { "*" } else { "" };
                    format!("{}{here} {}", speech.line, words.join(" "))
                });
                format!("{scene}: {}", all.collect::<Vec<_>>().join(" | "))
            });
            (scenes.collect::<Vec<_>>(), voice.near)
        };
        let near = |scene: &str, line: usize| Some((scene.to_string(), line));

        // The cursor is on the third line of the second speech
        let (bob, at) = said("BOB", "a", 5);
        assert_eq!(
            bob,
            [
                "a: 1 One. | 4* (low) Two. Three.",
                "b: 3 Five!",
                "c: 1 Six."
            ]
        );
        assert_eq!(at, near("a", 4));
        // Before the first line, and in someone else's
        assert_eq!(said("JIMMY", "a", 0).1, near("b", 1));
        assert_eq!(said("BOB", "b", 1), (said("BOB", "a", 2).0, near("a", 4)));
        // What they say together
        assert_eq!(said("BOB AND JIMMY", "a", 0).0, ["b: 3 Five!"]);
        assert_eq!(said("MIA", "a", 0), (Vec::new(), None));
        // A name that is still being typed is nobody yet
        assert_eq!(everyone(&scenes, &people), ["BOB", "JIMMY"]);
    }
}
