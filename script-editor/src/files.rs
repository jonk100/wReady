//! Reads and changes the files of the scripts on disk.
//!
//! Everything of a script is in its own folder, `src/content/scripts/<script>/`: `about.mdx`,
//! and a folder for each kind of file, such as `scenes` and `threads`. An id leaves the kind
//! out: the scene `show/episode-1/s1-shed` is `show/scenes/episode-1/s1-shed.mdx`.
//!
//! The file name of a scene or an episode is only a name: other files point to it, so it
//! never changes. The order of the script is in each file's `sceneNumber` or `episodeNumber`,
//! and a scene says in `episode` which one it is in.
//!
//! An episode without a number has no place in the series yet. Its scenes, and scenes that are
//! in no episode at all, have `unplaced` instead of a `sceneNumber`: their order among
//! themselves.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result};

use crate::blocks::{
    self, Block, Kind, drop_field, field, heading_facts, put_field, quoted, set_field, split_file,
    sync_heading,
};
use crate::insight::{Idea, Moment, Notes, Person, Spot};
use crate::profiles::{self, Profile, Sort};
use crate::search::{self, ABOUT, GROUPS, Place, Rename, Text};
use crate::threads::{self, Change};

#[derive(Debug, Clone, PartialEq)]
pub struct SceneFile {
    /// `project/episode-1/s1-name`: its path without the ending.
    pub id: String,
    pub title: String,
    /// Its place in the script. Without one: its place in its episode or among the unplaced.
    pub number: u32,
    /// `episode-1`, nothing in a film, or [`UNPLACED`].
    pub episode: String,
    pub raw: String,
}

/// Stands in the place of an episode for the scenes that are in none yet.
pub const UNPLACED: &str = "+unplaced";

#[derive(Debug, Clone, PartialEq)]
pub struct Episode {
    /// `episode-1`: the name of its file. It says nothing about the order.
    pub id: String,
    /// Empty until it gets a title.
    pub title: String,
    /// Its place in the series, if it has one yet.
    pub number: Option<u32>,
}
impl Episode {
    /// `Episode 3`, or its title when it has no place yet.
    pub fn name(&self) -> String {
        match self.number {
            Some(number) => format!("Episode {number}"),
            None if self.title.is_empty() => UNTITLED_EPISODE.into(),
            None => self.title.clone(),
        }
    }
    /// `Episode 3: The Firestorm`
    pub fn full_name(&self) -> String {
        match self.number {
            Some(_) if !self.title.is_empty() => format!("{}: {}", self.name(), self.title),
            _ => self.name(),
        }
    }
}

const UNTITLED_EPISODE: &str = "Untitled episode";

/// Everything that is written of a script, in order: what has no place yet comes last.
pub struct Contents {
    /// Whether it has no episodes.
    pub film: bool,
    pub episodes: Vec<Episode>,
    pub scenes: Vec<SceneFile>,
}

/// The order of a script.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Order {
    /// The episodes that have a place, first to last. None in a film.
    pub episodes: Vec<String>,
    /// Each scene's id with its episode, as in [`SceneFile`].
    pub scenes: Vec<(String, String)>,
}
impl Order {
    /// Whether scenes of this episode count as part of the script.
    fn has_place(&self, episode: &str) -> bool {
        episode.is_empty() || self.episodes.iter().any(|other| other == episode)
    }

    /// Each scene with its number.
    fn numbered(&self) -> Vec<(u32, &str, &str)> {
        let rank = |episode: &str| {
            let place = self.episodes.iter().position(|other| other == episode);
            place.unwrap_or(if episode.is_empty() { 0 } else { usize::MAX })
        };
        let mut scenes: Vec<&(String, String)> = self.scenes.iter().collect();
        scenes.sort_by_key(|(_, episode)| rank(episode));
        let mut last: HashMap<&str, u32> = HashMap::new();
        let numbers = scenes.into_iter().map(|(id, episode)| {
            let list = if self.has_place(episode) { "" } else { episode };
            let number = last.entry(list).or_default();
            *number += 1;
            (*number, id.as_str(), episode.as_str())
        });
        numbers.collect()
    }

    /// Puts a scene, which may be somewhere already, before another one or at the end of an
    /// episode.
    pub fn put(&mut self, id: &str, episode: &str, before: Option<&str>) {
        self.scenes.retain(|(other, _)| other != id);
        let scenes = &self.scenes;
        let at = before.and_then(|before| scenes.iter().position(|(other, _)| other == before));
        let scene = (id.to_string(), episode.to_string());
        self.scenes.insert(at.unwrap_or(scenes.len()), scene);
    }

    /// The scene after this one in its episode.
    pub fn next(&self, id: &str) -> Option<String> {
        let mut rest = self.scenes.iter().skip_while(|(other, _)| other != id);
        let (_, episode) = rest.next()?;
        let next = rest.find(|(_, other)| other == episode)?;
        Some(next.0.clone())
    }

    /// Puts an episode before another one or at the end, or takes its place away.
    pub fn put_episode(&mut self, id: &str, place: &EpisodePlace) {
        self.episodes.retain(|other| other != id);
        let at = match place {
            EpisodePlace::None => return,
            EpisodePlace::Last => None,
            EpisodePlace::Before(before) => self.episodes.iter().position(|other| other == before),
        };
        let at = at.unwrap_or(self.episodes.len());
        self.episodes.insert(at, id.to_string());
    }
}

/// Where an episode goes.
#[derive(Debug, Clone, PartialEq)]
pub enum EpisodePlace {
    Before(String),
    Last,
    None,
}

/// What a scene is called until it gets a title.
pub const NEW_SCENE: &str = "New scene";

pub enum Saved {
    Yes(String),
    /// The file is no longer what the editor started from. This is what it says now.
    ChangedElsewhere(String),
}

/// Syncthing keeps both versions of a file that was changed on two devices before they met:
/// `s1-name.sync-conflict-20261229-071403-ABCDEFG.mdx` is the spare one of `s1-name.mdx`.
const SPARE: &str = ".sync-conflict-";

/// A file of any kind before and after a change: `None` when it wasn't there.
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    pub kind: &'static str,
    pub id: String,
    pub back: Option<String>,
    pub known: Option<String>,
}

/// Another name for someone or something, and where.
#[derive(Debug, Clone, PartialEq)]
pub struct Everywhere {
    pub rename: Rename,
    /// The places in the scenes that stay as they are.
    pub except: Vec<Place>,
    /// The kinds of files that change too, besides the text of the scenes.
    pub kinds: Vec<&'static str>,
}

/// The files that got another name in them, and in how many places it was in the text of the
/// scenes and in the rest.
#[derive(Debug, PartialEq)]
pub struct Renamed {
    pub files: Vec<Written>,
    pub in_script: usize,
    pub elsewhere: usize,
}

/// Something that is there already, by its id, or a new one with this name.
#[derive(Debug, Clone, PartialEq)]
pub enum Named {
    Known(String),
    New(String),
}

/// Where an idea goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    Note(Sort, Named),
    /// Something a character says.
    Quote(Named),
    /// The description of a new thread, or the notes of one that is there.
    Thread(Named),
    /// A note on a scene, or the first words of a new one without a place.
    Scene(Named),
}

const IDEAS: &str = "ideas";
/// The notes on scenes.
const NOTES: &str = "notes";

/// The wReady folder. The lock makes each change read and write a file in one go, so a save
/// and a renumbering of the same scene can't undo each other.
#[derive(Clone)]
pub struct Library(PathBuf, Arc<Mutex<()>>);

fn today() -> String {
    jiff::ZonedDateTime::now().date().to_string()
}

/// Writes next to the file and then renames, so a failure never leaves half a scene.
fn replace_file(path: &Path, text: &str) -> io::Result<()> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let draft = path.with_file_name(format!(".{name}.tmp-{}", std::process::id()));
    let done = fs::File::create(&draft)
        .and_then(|mut file| {
            file.write_all(text.as_bytes())
                .and_then(|()| file.sync_all())
        })
        .and_then(|()| fs::rename(&draft, path));
    if done.is_err() {
        let _ = fs::remove_file(&draft);
    }
    done
}

/// Gives a changed text the line endings of the file it came from. Some of the older files
/// have Windows line endings, or both kinds. Lines before and after the change keep theirs;
/// new ones get the kind the file has most.
fn same_line_ends(current: &str, next: &str) -> String {
    let old: Vec<&str> = current.split_inclusive('\n').collect();
    let new: Vec<&str> = next.split_inclusive('\n').collect();
    let windows = old.iter().filter(|line| line.ends_with("\r\n")).count();
    if windows == 0 {
        return next.to_string();
    }
    let plain = |line: &str| line.trim_end_matches(['\r', '\n']).to_string();
    let same = |(a, b): &(&&str, &&str)| plain(a) == plain(b);
    let start = old.iter().zip(&new).take_while(same).count();
    let most = old.len().min(new.len()) - start;
    let end = old.iter().rev().zip(new.iter().rev());
    let end = end.take_while(same).count().min(most);
    let changed = new[start..new.len() - end].iter().map(|line| {
        if windows * 2 > old.len() && line.ends_with('\n') {
            plain(line) + "\r\n"
        } else {
            line.to_string()
        }
    });
    let before = old[..start].iter().map(|line| line.to_string());
    let after = old[old.len() - end..].iter().map(|line| line.to_string());
    before.chain(changed).chain(after).collect()
}

/// Where something is in the folder with the scripts: its id with the kind after the script.
fn inside(kind: &str, id: &str) -> String {
    match id.split_once('/') {
        Some((project, rest)) => format!("{project}/{kind}/{rest}"),
        None => format!("{id}/{kind}"),
    }
}

/// A file as the panel names it.
fn shown(kind: &str, id: &str) -> String {
    format!("src/content/scripts/{}", inside(kind, id))
}

/// A title as part of a file name.
fn slug(title: &str) -> String {
    let plain: String = title
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, '\'' | '’'))
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect();
    let words: Vec<&str> = plain.split_whitespace().collect();
    if words.is_empty() {
        "scene".into()
    } else {
        words.join("-")
    }
}

fn idea_file(text: &str) -> String {
    format!("{}\n", text.replace("\r\n", "\n").trim())
}

/// A note on a scene says in its frontmatter what it is about.
fn note_file(scene: &str, spot: Option<&Spot>, text: &str) -> String {
    let spot = spot.map_or(String::new(), |Spot { words, before }| {
        format!("words: {}\nbefore: {}\n", quoted(words), quoted(before))
    });
    let text = idea_file(text);
    format!("---\nscene: {}\n{spot}---\n\n{text}", quoted(scene))
}

/// A note whose words changed in its scene is about the new ones.
fn with_scene(raw: String, moved: &HashMap<String, search::Moved>) -> String {
    let (front, text) = split_file(&raw);
    let spot = field(front, "scene")
        .and_then(|scene| moved.get(&scene))
        .zip(field(front, "words"))
        .and_then(|(moved, words)| {
            let before = field(front, "before").unwrap_or_default();
            moved.follow(&Spot { words, before })
        });
    let Some(spot) = spot else {
        return raw;
    };
    let front = set_field(front, "words", &quoted(&spot.words));
    set_field(&front, "before", &quoted(&spot.before)) + text
}

/// Splits the file of an idea or a note into what it is about and its words.
fn split_idea<'a>(kind: &str, raw: &'a str) -> (&'a str, &'a str) {
    if kind == NOTES {
        split_file(raw)
    } else {
        ("", raw)
    }
}

fn kind_of(idea: &Idea) -> &'static str {
    if idea.scene.is_some() { NOTES } else { IDEAS }
}

/// Whether an episode's title is more than its number.
fn is_own_title(title: &str) -> bool {
    let number = title.strip_prefix("Episode ");
    title != UNTITLED_EPISODE && !number.is_some_and(|number| number.parse::<u32>().is_ok())
}

impl Library {
    /// Opens the wReady folder. Fails when there are no scripts in it.
    pub fn open(root: PathBuf) -> Result<Library> {
        let library = Library(root, Arc::default());
        fs::read_dir(library.scripts_folder())
            .with_context(|| format!("There are no scripts in {}", library.0.display()))?;
        Ok(library)
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.1.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn scripts_folder(&self) -> PathBuf {
        self.0.join("src/content/scripts")
    }
    /// Where something of one kind is. With only the name of a script, the folder of that kind.
    fn place(&self, kind: &str, id: &str) -> PathBuf {
        self.scripts_folder().join(inside(kind, id))
    }
    fn file(&self, id: &str) -> PathBuf {
        self.place("scenes", &format!("{id}.mdx"))
    }
    fn deleted(&self, id: &str) -> PathBuf {
        self.0.join(".backups/deleted").join(format!("{id}.mdx"))
    }
    fn deleted_episode(&self, project: &str, name: &str) -> PathBuf {
        let kept = self.0.join(".backups/deleted").join(project);
        kept.join("episodes").join(name)
    }

    /// The scripts that have scenes, each with its title, by title.
    pub fn scripts(&self) -> Vec<(String, String)> {
        fn has_scene(folder: &Path) -> bool {
            let entries = fs::read_dir(folder).into_iter().flatten().flatten();
            entries
                .map(|entry| entry.path())
                .any(|path| has_scene(&path) || path.extension().is_some_and(|end| end == "mdx"))
        }
        let entries = fs::read_dir(self.scripts_folder());
        let mut scripts: Vec<(String, String)> = entries
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|project| has_scene(&self.place("scenes", project)))
            .map(|project| (project.clone(), self.title(&project)))
            .collect();
        scripts.sort_by_key(|(_, title)| title.to_lowercase());
        scripts
    }

    pub fn title(&self, project: &str) -> String {
        self.about(project, "title")
            .unwrap_or_else(|| project.to_string())
    }

    /// What a script's own file says.
    fn about(&self, project: &str, key: &str) -> Option<String> {
        ["mdx", "md"].iter().find_map(|end| {
            let path = self.scripts_folder().join(project);
            let raw = fs::read_to_string(path.join(format!("about.{end}"))).ok()?;
            field(split_file(&raw).0, key)
        })
    }

    pub fn contents(&self, project: &str) -> Result<Contents> {
        let mut scenes = Vec::new();
        self.collect(project, &mut scenes)?;
        let named = scenes.iter().map(|scene| scene.episode.as_str());
        let episodes = self.episodes(project, named);
        let film = episodes.is_empty()
            && self.about(project, "type").as_deref() != Some("screenplay-series");
        for scene in &mut scenes {
            let front = split_file(&scene.raw).0;
            if scene.episode.is_empty() && !(film && field(front, "unplaced").is_none()) {
                scene.episode = UNPLACED.into();
            }
        }
        let rank = |scene: &SceneFile| {
            let place = episodes.iter().position(|ep| ep.id == scene.episode);
            place.unwrap_or(if scene.episode == UNPLACED {
                usize::MAX
            } else {
                0
            })
        };
        scenes.sort_by(|a, b| (rank(a), a.number, &a.id).cmp(&(rank(b), b.number, &b.id)));
        Ok(Contents {
            film,
            episodes,
            scenes,
        })
    }

    /// The episodes that have a file or are named by a scene.
    fn episodes<'a>(&self, project: &str, named: impl Iterator<Item = &'a str>) -> Vec<Episode> {
        let files = self.texts("episodes", project, &mut Vec::new(), &mut Vec::new());
        let mut episodes: Vec<Episode> = files
            .into_iter()
            .map(|(id, raw)| {
                let text = |key| field(split_file(&raw).0, key).unwrap_or_default();
                let title = text("title");
                Episode {
                    id: id.rsplit('/').next().unwrap_or_default().to_string(),
                    title: if is_own_title(&title) {
                        title
                    } else {
                        String::new()
                    },
                    number: text("episodeNumber").parse().ok(),
                }
            })
            .collect();
        for id in named.collect::<BTreeSet<&str>>() {
            let is_episode = !id.is_empty() && id != UNPLACED;
            if is_episode && !episodes.iter().any(|episode| episode.id == id) {
                episodes.push(Episode {
                    id: id.to_string(),
                    title: String::new(),
                    number: id
                        .strip_prefix("episode-")
                        .and_then(|number| number.parse().ok()),
                });
            }
        }
        episodes.sort_by_cached_key(|episode| {
            (
                episode.number.unwrap_or(u32::MAX),
                episode.title.to_lowercase(),
                episode.id.clone(),
            )
        });
        episodes
    }

    /// Every scene of a project, in script order.
    #[cfg(test)]
    pub fn list(&self, project: &str) -> Result<Vec<SceneFile>> {
        Ok(self.contents(project)?.scenes)
    }

    fn collect(&self, folder: &str, scenes: &mut Vec<SceneFile>) -> Result<()> {
        for entry in fs::read_dir(self.place("scenes", folder))? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if entry.path().is_dir() {
                self.collect(&format!("{folder}/{name}"), scenes)?;
            } else if let Some(name) = name.strip_suffix(".mdx").filter(|n| !n.contains(SPARE)) {
                scenes.push(self.read(&format!("{folder}/{name}"))?);
            }
        }
        Ok(())
    }

    /// What one file says. [`Library::contents`] also knows which scenes are unplaced.
    pub fn read(&self, id: &str) -> Result<SceneFile> {
        let raw = self.read_raw(id)?;
        let front = split_file(&raw).0;
        let text = |key| field(front, key).unwrap_or_default();
        let title = text("title");
        Ok(SceneFile {
            id: id.to_string(),
            title: if title.is_empty() {
                "Untitled".into()
            } else {
                title
            },
            number: text("sceneNumber")
                .parse()
                .or(text("unplaced").parse())
                .unwrap_or(0),
            episode: text("episode")
                .rsplit('/')
                .next()
                .unwrap_or_default()
                .to_string(),
            raw,
        })
    }

    fn read_raw(&self, id: &str) -> Result<String> {
        fs::read_to_string(self.file(id)).with_context(|| format!("The file of {id} can't be read"))
    }

    /// The spare versions of a file.
    fn spares(&self, file: &Path) -> Vec<PathBuf> {
        let start = format!(
            "{}{SPARE}",
            file.file_stem().unwrap_or_default().to_string_lossy()
        );
        let entries = fs::read_dir(file.parent().unwrap_or(&self.0));
        let mut spares: Vec<PathBuf> = entries
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(&start))
            .map(|entry| entry.path())
            .collect();
        spares.sort();
        spares
    }

    /// Whether another device has a different text for a scene.
    pub fn has_spare(&self, id: &str) -> bool {
        let text = |raw: String| split_file(&raw).1.to_string();
        let Ok(own) = self.read_raw(id).map(text) else {
            return false;
        };
        let other = |path: &PathBuf| fs::read_to_string(path).is_ok_and(|raw| text(raw) != own);
        self.spares(&self.file(id)).iter().any(other)
    }

    /// Ends a choice between two versions of a scene. Both are kept in `.backups/versions/`.
    pub fn choose(&self, id: &str, spare: bool) -> Result<()> {
        let _lock = self.lock();
        let current = self.read_raw(id)?;
        let spares = self.spares(&self.file(id));
        let folder = self.keep_version(id, "mdx", &current)?;
        if spare && let Some(newest) = spares.last() {
            let raw = fs::read_to_string(newest)?;
            let body = split_file(&raw).1;
            let (front, old_body) = split_file(&current);
            self.change(id, &current, &(sync_heading(front, old_body, body) + body))?;
        }
        for path in spares {
            fs::rename(&path, folder.join(path.file_name().unwrap_or_default()))?;
        }
        Ok(())
    }

    /// Keeps a version that may not be chosen, and returns the folder it is in.
    fn keep_version(&self, id: &str, end: &str, current: &str) -> Result<PathBuf> {
        let folder = self.0.join(".backups/versions").join(today()).join(id);
        fs::create_dir_all(&folder)?;
        let now = jiff::Timestamp::now().as_millisecond();
        fs::write(folder.join(format!("{now}.{end}")), current)?;
        Ok(folder)
    }

    /// Writes a scene. The first change of a day keeps the scene as it was in `.backups/`.
    fn change(&self, id: &str, current: &str, next: &str) -> Result<()> {
        if next == current {
            return Ok(());
        }
        self.back_up("scenes", &format!("{id}.mdx"), current)?;
        Ok(replace_file(&self.file(id), next)?)
    }

    /// Keeps the first version of the day of a file.
    fn back_up(&self, kind: &str, name: &str, current: &str) -> Result<()> {
        let folder = self.0.join(".backups").join(kind).join(today());
        let backup = folder.join(name);
        fs::create_dir_all(backup.parent().unwrap_or(&self.0))?;
        match fs::File::create_new(&backup) {
            Ok(mut file) => file.write_all(current.as_bytes())?,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        Ok(())
    }

    /// Saves a scene's text. `known` is the file as the editor last saw it. Changes from
    /// elsewhere to the frontmatter only, such as a new scene number, stay as they are.
    pub fn save(&self, id: &str, known: &str, body: &str) -> Result<Saved> {
        let _lock = self.lock();
        let current = self.read_raw(id)?;
        let (front, old_body) = split_file(&current);
        if old_body != split_file(known).1 {
            return Ok(Saved::ChangedElsewhere(current));
        }
        let next = sync_heading(front, old_body, body) + body;
        self.change(id, &current, &next)?;
        Ok(Saved::Yes(next))
    }

    pub fn rename(&self, id: &str, title: &str) -> Result<()> {
        let _lock = self.lock();
        let current = self.read_raw(id)?;
        let (front, body) = split_file(&current);
        self.change(
            id,
            &current,
            &(set_field(front, "title", &quoted(title)) + body),
        )
    }

    /// Numbers the episodes and the scenes 1, 2, 3… in this order and puts each scene in its
    /// episode. Only files where that changes something are written.
    pub fn arrange(&self, project: &str, order: &Order) -> Result<()> {
        let _lock = self.lock();
        let named = order.scenes.iter().map(|(_, episode)| episode.as_str());
        let episodes = self.episodes(project, named);
        let there = |id: &&String| episodes.iter().any(|episode| episode.id == **id);
        let places: Vec<&String> = order.episodes.iter().filter(there).collect();
        for episode in &episodes {
            let place = places.iter().position(|id| **id == episode.id);
            let number = place.map(|index| index as u32 + 1);
            if number != episode.number {
                let episode = Episode {
                    number,
                    ..episode.clone()
                };
                self.write_episode(project, &episode)?;
            }
        }
        for (number, id, episode) in order.numbered() {
            let current = self.read_raw(id)?;
            let (front, body) = split_file(&current);
            let (key, other) = if order.has_place(episode) {
                ("sceneNumber", "unplaced")
            } else {
                ("unplaced", "sceneNumber")
            };
            let mut front = put_field(front, key, &number.to_string(), &[other]);
            if episode.is_empty() || episode == UNPLACED {
                front = drop_field(&front, "episode");
            } else {
                let place = quoted(&format!("{project}/{episode}"));
                front = put_field(&front, "episode", &place, &[]);
            }
            self.change(id, &current, &(front + body))?;
        }
        Ok(())
    }

    /// Writes the title and the number of an episode, in a new file if there is none.
    fn write_episode(&self, project: &str, episode: &Episode) -> Result<()> {
        let id = format!("{project}/{}", episode.id);
        // Without a title of its own it is called by its number
        let title = match episode.title.as_str() {
            "" => episode.name(),
            title => title.to_string(),
        };
        let Ok((name, current)) = self.text_of("episodes", &id) else {
            return self.create_episode(project, episode, &title);
        };
        let raw = current.replace("\r\n", "\n");
        let (front, body) = split_file(&raw);
        let front = put_field(front, "title", &quoted(&title), &[]);
        let front = match episode.number {
            Some(number) => put_field(&front, "episodeNumber", &number.to_string(), &[]),
            None => drop_field(&front, "episodeNumber"),
        };
        let next = same_line_ends(&current, &(front + body));
        self.write_text("episodes", &name, &current, &next)
    }

    /// Makes the file of an episode.
    fn create_episode(&self, project: &str, episode: &Episode, title: &str) -> Result<()> {
        let path = self.place("episodes", &format!("{project}/{}.mdx", episode.id));
        fs::create_dir_all(path.parent().unwrap_or(&self.0))?;
        let number = episode
            .number
            .map_or(String::new(), |number| format!("episodeNumber: {number}\n"));
        let text = format!(
            "---\ntitle: {}\nproject: {}\n{number}---\n",
            quoted(title),
            quoted(project)
        );
        Ok(fs::File::create_new(path)?.write_all(text.as_bytes())?)
    }

    /// Starts a script with one empty scene and returns its name. A series starts with its
    /// first episode; a film has none.
    pub fn new_script(&self, title: &str, series: bool) -> Result<String> {
        let project = slug(title);
        let folder = self.scripts_folder().join(&project);
        match fs::create_dir(&folder) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                anyhow::bail!("there is a script with this name already")
            }
            made => made?,
        }
        let kind = if series {
            "screenplay-series"
        } else {
            "standalone-film"
        };
        let about = format!("---\ntitle: {}\ntype: \"{kind}\"\n---\n", quoted(title));
        fs::write(folder.join("about.mdx"), about)?;
        if series {
            self.new_episode(&project, Order::default(), "")?;
        } else {
            self.create(&project, "", Some(1), NEW_SCENE, "INT.")?;
        }
        Ok(project)
    }

    /// Adds an episode with one empty scene: after the last one, or without a place when it
    /// has a title. Returns the scene's id and the episode.
    pub fn new_episode(
        &self,
        project: &str,
        mut order: Order,
        title: &str,
    ) -> Result<(String, String)> {
        let number = order.episodes.len() as u32 + 1;
        let name = match title {
            "" => format!("episode-{number}"),
            title => slug(title),
        };
        let named = order.scenes.iter().map(|(_, episode)| episode.as_str());
        let known = self.episodes(project, named);
        let names = (1..).map(|extra| match extra {
            1 => name.clone(),
            extra => format!("{name}-{extra}"),
        });
        let mut free = names.filter(|name| !known.iter().any(|episode| episode.id == *name));
        let episode = Episode {
            id: free.next().context("there is no name left")?,
            title: title.to_string(),
            number: title.is_empty().then_some(number),
        };
        self.write_episode(project, &episode)?;
        if episode.number.is_some() {
            order.episodes.push(episode.id.clone());
        }
        let scene = self.add_scene(project, order, &episode.id, None, NEW_SCENE, "INT.")?;
        Ok((scene, episode.id))
    }

    pub fn rename_episode(&self, project: &str, episode: &Episode) -> Result<()> {
        let _lock = self.lock();
        self.write_episode(project, episode)
    }

    /// Takes away an episode that has no scenes. Its file moves to `.backups/deleted/`.
    pub fn delete_episode(&self, project: &str, episode: &str) -> Result<()> {
        let (name, _) = self.text_of("episodes", &format!("{project}/{episode}"))?;
        let own = name.rsplit('/').next().unwrap_or_default();
        let kept = self.deleted_episode(project, own);
        fs::create_dir_all(kept.parent().unwrap_or(&self.0))?;
        Ok(fs::rename(self.place("episodes", &name), kept)?)
    }

    pub fn restore_episode(&self, project: &str, episode: &str) -> Result<()> {
        for end in ["mdx", "md"] {
            let name = format!("{episode}.{end}");
            let kept = self.deleted_episode(project, &name);
            if kept.exists() {
                let file = self.place("episodes", &format!("{project}/{name}"));
                anyhow::ensure!(!file.exists(), "There is a new episode in its place");
                return Ok(fs::rename(kept, file)?);
            }
        }
        anyhow::bail!("its file is gone")
    }

    /// Adds a scene before another one, or at the end of an episode or of the unplaced
    /// scenes, and numbers the others again. Returns its id.
    pub fn add_scene(
        &self,
        project: &str,
        mut order: Order,
        episode: &str,
        before: Option<&str>,
        title: &str,
        heading: &str,
    ) -> Result<String> {
        const NEW: &str = "";
        order.put(NEW, episode, before);
        let numbered = order.numbered();
        let number = numbered.iter().find(|(_, id, _)| *id == NEW);
        let number = number.map_or(1, |(number, ..)| *number);
        let place = order.has_place(episode).then_some(number);
        let id = self.create(project, episode, place, title, heading)?;
        for scene in &mut order.scenes {
            if scene.0 == NEW {
                scene.0.clone_from(&id);
            }
        }
        self.arrange(project, &order)?;
        Ok(id)
    }

    /// Creates a scene's file and returns its id. Its number is in the file name for as long
    /// as it lasts; without a place there is none.
    fn create(
        &self,
        project: &str,
        episode: &str,
        number: Option<u32>,
        title: &str,
        heading: &str,
    ) -> Result<String> {
        let heading = heading.to_uppercase();
        let (place, time) = heading_facts(&heading);
        // A film's scenes are in no episode either
        let episode = if episode == UNPLACED { "" } else { episode };
        let episode_line = (!episode.is_empty())
            .then(|| format!("episode: {}", quoted(&format!("{project}/{episode}"))));
        let lines = [
            "---".to_string(),
            format!("project: {}", quoted(project)),
            format!("title: {}", quoted(title)),
            format!("heading: {}", quoted(&heading)),
            // Numbering all of them sets the right one
            number.map_or("unplaced: 0".into(), |n| format!("sceneNumber: {n}")),
            "location: []".to_string(),
            format!("timeOfDay: {}", quoted(time.as_deref().unwrap_or("DAY"))),
            format!("intOrExt: {}", quoted(place.as_deref().unwrap_or("INT"))),
        ];
        let end = [
            "characters: []".to_string(),
            "status: \"first-draft\"".to_string(),
            "---".to_string(),
            format!("s-{heading}\n"),
        ];
        let lines: Vec<String> = lines.into_iter().chain(episode_line).chain(end).collect();
        let text = lines.join("\n");
        let name = number.map_or(slug(title), |n| format!("s{n}-{}", slug(title)));
        let folder = format!("{project}/{episode}");
        let folder = folder.trim_end_matches('/');
        fs::create_dir_all(self.place("scenes", folder))?;
        for extra in 1.. {
            let id = match extra {
                1 => format!("{folder}/{name}"),
                extra => format!("{folder}/{name}-{extra}"),
            };
            match fs::File::create_new(self.file(&id)) {
                Ok(mut file) => {
                    file.write_all(text.as_bytes())?;
                    return Ok(id);
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        unreachable!("there is always another number")
    }

    /// Takes a scene out of the script. Its file moves to `.backups/deleted/`.
    pub fn delete(&self, id: &str) -> Result<()> {
        let kept = self.deleted(id);
        fs::create_dir_all(kept.parent().unwrap_or(&self.0))?;
        Ok(fs::rename(self.file(id), kept)?)
    }

    pub fn restore(&self, id: &str) -> Result<()> {
        let file = self.file(id);
        anyhow::ensure!(!file.exists(), "There is a new scene in its place");
        Ok(fs::rename(self.deleted(id), file)?)
    }

    /// The characters, the threads, the ideas and the notes of a project.
    pub fn notes(&self, project: &str) -> Notes {
        let mut notes = Notes::default();
        for sort in Sort::ALL {
            let mut spares = Vec::new();
            for (id, raw) in self.texts(sort.folder(), project, &mut notes.problems, &mut spares) {
                let person = match sort {
                    Sort::Character => {
                        serde_saphyr::from_str::<Person>(threads::facts(&raw)).map(Some)
                    }
                    Sort::Location => Ok(None),
                };
                let (Ok(person), Ok(mut profile)) = (person, Profile::read(sort, &id, &raw)) else {
                    notes.problems.push(shown(sort.folder(), &id));
                    continue;
                };
                if let Some(mut person) = person {
                    person.id.clone_from(&id);
                    notes.people.push(person);
                }
                let start = format!("{}{SPARE}", shown(sort.folder(), &id));
                if spares.iter().any(|spare| spare.starts_with(&start)) {
                    profile.other = self.other_lines(sort.folder(), &id, &raw);
                }
                notes.profiles.push(profile);
            }
        }
        notes
            .profiles
            .sort_by_key(|profile| profile.name.to_lowercase());
        for (id, raw) in self.texts("threads", project, &mut notes.problems, &mut notes.spares) {
            match threads::read(threads::facts(&raw)) {
                Ok(mut thread) => {
                    thread.id = id;
                    notes.threads.push(thread);
                }
                Err(_) => notes.problems.push(shown("threads", &id)),
            }
        }
        notes.ideas = self.ideas(IDEAS, project, &mut notes.problems);
        notes.on_scenes = self.ideas(NOTES, project, &mut notes.problems);
        notes
    }

    /// Changes what scenes do to a thread. Returns its file before and after.
    pub fn mark(&self, thread: &str, change: &Change) -> Result<(String, String)> {
        let _lock = self.lock();
        let (name, current) = self.text_of("threads", thread)?;
        let next = threads::edit(&current.replace("\r\n", "\n"), change)?;
        let next = same_line_ends(&current, &next);
        self.write_text("threads", &name, &current, &next)?;
        Ok((current, next))
    }

    /// Puts files back as they were, unless one of them was changed again since. Those that
    /// weren't there before go to `.backups/deleted/`.
    pub fn put_back(&self, files: &[Written]) -> Result<()> {
        let _lock = self.lock();
        let now = |file: &Written| self.text_of(file.kind, &file.id).ok();
        for file in files {
            let current = now(file).map(|(_, raw)| raw);
            anyhow::ensure!(current == file.known, "it was changed again since");
        }
        for file in files {
            match (now(file), &file.back) {
                (Some((name, current)), Some(back)) => {
                    self.write_text(file.kind, &name, &current, back)?;
                }
                (Some((name, _)), None) => self.take_away(file.kind, &name)?,
                (None, Some(back)) => {
                    replace_file(&self.place(file.kind, &format!("{}.md", file.id)), back)?;
                }
                (None, None) => {}
            }
        }
        Ok(())
    }

    /// Moves a file to `.backups/deleted/`.
    fn take_away(&self, kind: &str, name: &str) -> Result<()> {
        let kept = self.0.join(".backups/deleted").join(inside(kind, name));
        fs::create_dir_all(kept.parent().unwrap_or(&self.0))?;
        Ok(fs::rename(self.place(kind, name), kept)?)
    }

    /// The ideas or the notes of a script, the newest first. A second version from another
    /// device is one of its own, so nothing is lost.
    fn ideas(&self, kind: &str, project: &str, problems: &mut Vec<String>) -> Vec<Idea> {
        let mut spares = Vec::new();
        let mut found = self.texts(kind, project, problems, &mut spares);
        for spare in spares {
            let name = spare.rsplit('/').next().unwrap_or_default();
            let id = format!("{project}/{name}");
            if let Ok((_, raw)) = self.text_of(kind, &id)
                && !found.iter().any(|(_, text)| text.trim() == raw.trim())
            {
                found.push((id, raw.replace("\r\n", "\n")));
            }
        }
        found.sort();
        let mut ideas = Vec::new();
        for (id, raw) in found.into_iter().rev() {
            let (front, text) = split_idea(kind, &raw);
            let scene = field(front, "scene");
            if kind == NOTES && scene.is_none() {
                problems.push(shown(kind, &id));
                continue;
            }
            let words = field(front, "words").filter(|words| !words.is_empty());
            let spot = words.map(|words| Spot {
                words,
                before: field(front, "before").unwrap_or_default(),
            });
            let text = text.trim().to_string();
            if !text.is_empty() {
                ideas.push(Idea {
                    id,
                    text,
                    scene,
                    spot,
                });
            }
        }
        ideas
    }

    /// Writes an idea down.
    pub fn new_idea(&self, project: &str, text: &str) -> Result<()> {
        self.create_dated(IDEAS, project, &idea_file(text))?;
        Ok(())
    }

    /// Writes down a note on a scene, or on some words in it.
    pub fn new_note(&self, scene: &str, spot: Option<&Spot>, text: &str) -> Result<Written> {
        let project = scene.split('/').next().unwrap_or_default();
        let raw = note_file(scene, spot, text);
        Ok(Written {
            kind: NOTES,
            id: self.create_dated(NOTES, project, &raw)?,
            back: None,
            known: Some(raw),
        })
    }

    /// Makes a file named after the time and returns its id.
    fn create_dated(&self, kind: &str, project: &str, raw: &str) -> Result<String> {
        let _lock = self.lock();
        let time = jiff::ZonedDateTime::now()
            .strftime("%Y-%m-%d-%H%M%S")
            .to_string();
        fs::create_dir_all(self.place(kind, project))?;
        for extra in 1.. {
            let id = match extra {
                1 => format!("{project}/{time}"),
                extra => format!("{project}/{time}-{extra}"),
            };
            match fs::File::create_new(self.place(kind, &format!("{id}.md"))) {
                Ok(mut file) => {
                    file.write_all(raw.as_bytes())?;
                    return Ok(id);
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
        unreachable!("there is always another number")
    }

    /// Gives an idea or a note another text.
    pub fn edit_idea(&self, idea: &Idea, text: &str) -> Result<()> {
        let _lock = self.lock();
        let kind = kind_of(idea);
        let (name, current) = self.text_of(kind, &idea.id)?;
        let next = match &idea.scene {
            Some(scene) => note_file(scene, idea.spot.as_ref(), text),
            None => idea_file(text),
        };
        self.write_text(kind, &name, &current, &next)
    }

    /// Takes an idea or a note out of the list, unless it says something else by now.
    pub fn delete_idea(&self, idea: &Idea) -> Result<Written> {
        let _lock = self.lock();
        let (name, current) = self.unchanged(idea)?;
        let kind = kind_of(idea);
        self.take_away(kind, &name)?;
        Ok(Written {
            kind,
            id: idea.id.clone(),
            back: Some(current),
            known: None,
        })
    }

    fn unchanged(&self, idea: &Idea) -> Result<(String, String)> {
        let kind = kind_of(idea);
        let (name, current) = self.text_of(kind, &idea.id)?;
        let raw = current.replace("\r\n", "\n");
        let same = split_idea(kind, &raw).1.trim() == idea.text;
        anyhow::ensure!(same, "it was changed on another device in the meantime");
        Ok((name, current))
    }

    /// Writes an idea where it belongs and takes it out of the list, in that order. Returns
    /// both files, to put them back. Only a new scene needs the order of the script.
    pub fn move_idea(
        &self,
        project: &str,
        idea: &Idea,
        target: Target,
        order: Order,
    ) -> Result<Vec<Written>> {
        self.unchanged(idea)?;
        let text = idea.text.clone();
        let there = match target {
            Target::Note(sort, to) => {
                let section = profiles::NOTES.to_string();
                self.write_in_profile(project, sort, to, &profiles::Change::Note { section, text })?
            }
            Target::Quote(to) => {
                let about = String::new();
                let change = profiles::Change::Quote { text, about };
                self.write_in_profile(project, Sort::Character, to, &change)?
            }
            Target::Thread(Named::Known(id)) => self.add_to_thread(id, &text)?,
            Target::Thread(Named::New(title)) => {
                let raw = threads::create(project, &title, &text, None);
                let id = self.create_thread(project, &title, &raw)?;
                Written {
                    kind: "threads",
                    id,
                    back: None,
                    known: Some(raw),
                }
            }
            Target::Scene(Named::Known(id)) => self.new_note(&id, None, &text)?,
            Target::Scene(Named::New(title)) => self.scene_from(project, order, &title, &text)?,
        };
        let gone = self.delete_idea(idea);
        let gone = gone.context("it was added there, but it is still in Ideas too")?;
        Ok(vec![gone, there])
    }

    fn write_in_profile(
        &self,
        project: &str,
        sort: Sort,
        to: Named,
        change: &profiles::Change,
    ) -> Result<Written> {
        let (id, new) = match to {
            Named::Known(id) => (id, false),
            Named::New(name) => (self.new_profile(project, sort, &name, "")?.0, true),
        };
        let (back, known) = self.edit_profile(sort, &id, change)?;
        Ok(Written {
            kind: sort.folder(),
            id,
            back: (!new).then_some(back),
            known: Some(known),
        })
    }

    fn add_to_thread(&self, id: String, text: &str) -> Result<Written> {
        let _lock = self.lock();
        let (name, current) = self.text_of("threads", &id)?;
        let raw = current.replace("\r\n", "\n");
        let notes = threads::read(threads::facts(&raw))?.notes;
        let notes = format!("{}\n\n{text}", notes.trim());
        let next = profiles::set_fact(&raw, "notes", Some(&notes.trim().into()))?;
        let next = same_line_ends(&current, &next);
        self.write_text("threads", &name, &current, &next)?;
        Ok(Written {
            kind: "threads",
            id,
            back: Some(current),
            known: Some(next),
        })
    }

    fn scene_from(&self, project: &str, order: Order, title: &str, text: &str) -> Result<Written> {
        let id = self.add_scene(project, order, UNPLACED, None, title, "INT.")?;
        let _lock = self.lock();
        let raw = self.read_raw(&id)?;
        let (front, body) = split_file(&raw);
        let mut scene = blocks::parse(body, blocks::From::File);
        let lines = text.lines().filter(|line| !line.trim().is_empty());
        scene.blocks.extend(lines.map(|line| Block {
            kind: Kind::Action,
            text: line.trim().into(),
            source: None,
        }));
        let next = format!("{front}{}", blocks::write(&scene.blocks, &scene.tail));
        replace_file(&self.file(&id), &next)?;
        Ok(Written {
            kind: "scenes",
            id,
            back: None,
            known: Some(next),
        })
    }

    /// Makes a change to a profile. Returns its file before and after.
    pub fn edit_profile(
        &self,
        sort: Sort,
        id: &str,
        change: &profiles::Change,
    ) -> Result<(String, String)> {
        let _lock = self.lock();
        let (name, current) = self.text_of(sort.folder(), id)?;
        let text = current.replace("\r\n", "\n");
        let next = profiles::edit(&text, change, name.ends_with(".mdx"))?;
        let next = same_line_ends(&current, &next);
        if next != current {
            self.write_text(sort.folder(), &name, &current, &next)?;
        }
        Ok((current, next))
    }

    /// Creates a profile, in one of the folders of its kind if a group is given. Returns its
    /// id and what is in the file.
    pub fn new_profile(
        &self,
        project: &str,
        sort: Sort,
        name: &str,
        group: &str,
    ) -> Result<(String, String)> {
        let _lock = self.lock();
        let folder = format!("{project}/{group}");
        let id = format!("{}/{}", folder.trim_end_matches('/'), slug(name));
        anyhow::ensure!(
            self.text_of(sort.folder(), &id).is_err(),
            "there is a {} with this name already",
            sort.one()
        );
        let path = self.place(sort.folder(), &format!("{id}.md"));
        fs::create_dir_all(path.parent().unwrap_or(&self.0))?;
        let raw = profiles::create(project, name);
        fs::File::create_new(path)?.write_all(raw.as_bytes())?;
        Ok((id, raw))
    }

    /// The newest other version of a file, if it says something else.
    fn other_version(&self, kind: &str, id: &str) -> Option<String> {
        let (name, current) = self.text_of(kind, id).ok()?;
        let spares = self.spares(&self.place(kind, &name));
        let other = fs::read_to_string(spares.last()?).ok()?;
        (other != current).then_some(other)
    }

    /// The lines that only the other version of a file has.
    fn other_lines(&self, kind: &str, id: &str, raw: &str) -> Option<Vec<String>> {
        let other = self.other_version(kind, id)?;
        let own: Vec<&str> = raw.lines().collect();
        let new = other.lines().filter(|line| !own.contains(line));
        Some(new.map(str::to_string).collect())
    }

    /// Ends a choice between two versions of a profile. Both are kept in `.backups/versions/`.
    pub fn choose_profile(&self, sort: Sort, id: &str, spare: bool) -> Result<()> {
        let _lock = self.lock();
        let (name, current) = self.text_of(sort.folder(), id)?;
        let end = name.rsplit('.').next().unwrap_or("md");
        let folder = self.keep_version(&inside(sort.folder(), id), end, &current)?;
        if spare && let Some(other) = self.other_version(sort.folder(), id) {
            self.write_text(sort.folder(), &name, &current, &other)?;
        }
        for path in self.spares(&self.place(sort.folder(), &name)) {
            fs::rename(&path, folder.join(path.file_name().unwrap_or_default()))?;
        }
        Ok(())
    }

    /// Creates a thread's file with its first scene.
    pub fn new_thread(
        &self,
        project: &str,
        title: &str,
        character: Option<&str>,
        moment: Moment,
    ) -> Result<()> {
        let raw = threads::create(project, title, "", character);
        let raw = threads::edit(&raw, &Change::Add(moment))?;
        self.create_thread(project, title, &raw)?;
        Ok(())
    }

    /// Makes the file of a thread and returns its id.
    fn create_thread(&self, project: &str, title: &str, raw: &str) -> Result<String> {
        let _lock = self.lock();
        let folder = self.place("threads", project);
        fs::create_dir_all(&folder)?;
        let name = slug(title);
        let path = folder.join(format!("{name}.md"));
        let mut file = match fs::File::create_new(path) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                anyhow::bail!("there is a thread with this name already")
            }
            file => file?,
        };
        file.write_all(raw.as_bytes())?;
        Ok(format!("{project}/{name}"))
    }

    /// The name and the text of the file of a thread or a profile.
    fn text_of(&self, kind: &str, id: &str) -> Result<(String, String)> {
        ["md", "mdx"]
            .iter()
            .find_map(|end| {
                let name = format!("{id}.{end}");
                let raw = fs::read_to_string(self.place(kind, &name)).ok()?;
                Some((name, raw))
            })
            .context("its file can't be read")
    }

    fn write_text(&self, kind: &str, name: &str, current: &str, next: &str) -> Result<()> {
        self.back_up(kind, name, current)?;
        Ok(replace_file(&self.place(kind, name), next)?)
    }

    /// Every file of one kind, by its id.
    fn texts(
        &self,
        kind: &str,
        folder: &str,
        problems: &mut Vec<String>,
        spares: &mut Vec<String>,
    ) -> Vec<(String, String)> {
        let entries = fs::read_dir(self.place(kind, folder));
        let mut found = Vec::new();
        for entry in entries.into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = entry.path();
            if name.starts_with('.') {
                continue;
            }
            if path.is_dir() {
                found.extend(self.texts(kind, &format!("{folder}/{name}"), problems, spares));
            } else if let Some(name) = name.strip_suffix(".mdx").or(name.strip_suffix(".md")) {
                let id = format!("{folder}/{name}");
                if name.contains(SPARE) {
                    spares.push(shown(kind, &id));
                    continue;
                }
                match fs::read_to_string(path) {
                    Ok(raw) => {
                        // Some of the older files have Windows line endings
                        let raw = raw.replace("\r\n", "\n");
                        found.push((id, raw));
                    }
                    Err(_) => problems.push(shown(kind, &id)),
                }
            }
        }
        found.sort();
        found
    }

    /// Every file of a script, except second versions from another device.
    pub fn everything(&self, project: &str) -> Vec<Text> {
        let mut found = Vec::new();
        for kind in GROUPS.iter().flat_map(|(_, kinds)| *kinds).copied() {
            let ids = if kind == ABOUT {
                vec![format!("{project}/about")]
            } else {
                let all = self.texts(kind, project, &mut Vec::new(), &mut Vec::new());
                all.into_iter().map(|(id, _)| id).collect()
            };
            // Read again, because these are written back with the line ends they have
            found.extend(ids.into_iter().filter_map(|id| {
                let raw = self.text_of(kind, &id).ok()?.1;
                Some(Text { kind, id, raw })
            }));
        }
        found
    }

    /// Gives a name another one in every scene and in these kinds of files, all or nothing.
    /// The words that a note is about change along with their scene.
    pub fn rename_everywhere(&self, project: &str, change: &Everywhere) -> Result<Renamed> {
        let _lock = self.lock();
        let Everywhere {
            rename,
            except,
            kinds,
        } = change;
        let texts = self.everything(project);
        let mut moved = HashMap::new();
        let mut done = Renamed {
            files: Vec::new(),
            in_script: 0,
            elsewhere: 0,
        };
        // The scenes come before the notes on them
        for Text { kind, id, raw } in texts {
            let mut next = raw.clone();
            if kind == "scenes" {
                let (front, body) = split_file(&raw);
                let mut text = blocks::parse(body, blocks::From::File);
                let own = rename.in_blocks(&id, &mut text.blocks, except);
                if own.count() > 0 {
                    done.in_script += own.count();
                    let body = blocks::write(&text.blocks, &text.tail);
                    next = sync_heading(front, split_file(&raw).1, &body) + &body;
                    moved.insert(id.clone(), own);
                }
            }
            if kinds.contains(&kind) {
                let (changed, count) = rename.in_file(kind, &next);
                done.elsewhere += count;
                next = changed;
            }
            if kind == NOTES {
                next = with_scene(next, &moved);
            }
            if next == raw {
                continue;
            }
            anyhow::ensure!(
                search::still_reads(&raw, &next),
                "the new name doesn't fit in {}",
                shown(kind, &id)
            );
            done.files.push(Written {
                kind,
                id,
                back: Some(raw),
                known: Some(next),
            });
        }
        for (index, file) in done.files.iter().enumerate() {
            let write = |file: &Written, from: &Option<String>, to: &Option<String>| {
                let name = self.text_of(file.kind, &file.id)?.0;
                let (from, to) = (from.as_deref(), to.as_deref());
                self.write_text(
                    file.kind,
                    &name,
                    from.unwrap_or_default(),
                    to.unwrap_or_default(),
                )
            };
            if let Err(error) = write(file, &file.back, &file.known) {
                for file in &done.files[..index] {
                    write(file, &file.known, &file.back)
                        .context("only some of the files were changed")?;
                }
                return Err(error);
            }
        }
        Ok(done)
    }

    /// How many beats belong to a scene.
    pub fn beats_of(&self, id: &str) -> usize {
        fn count(folder: &Path, id: &str) -> usize {
            let entries = fs::read_dir(folder).into_iter().flatten().flatten();
            entries
                .map(|entry| match entry.path() {
                    path if path.is_dir() => count(&path, id),
                    path => fs::read_to_string(path)
                        .is_ok_and(|raw| field(split_file(&raw).0, "scene").as_deref() == Some(id))
                        as usize,
                })
                .sum()
        }
        let project = id.split('/').next().unwrap_or_default();
        count(&self.place("beats", project), id)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::blocks::{From, Kind, parse, write};
    use crate::insight::Effect;

    /// A wReady folder of its own with three scenes in two episodes. Gone when dropped.
    pub struct Sample(pub PathBuf);
    impl Drop for Sample {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    pub fn sample(name: &str) -> (Sample, Library) {
        let root = std::env::temp_dir().join(format!("wready-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (episode, name, number) in [(1, "shed", 1), (1, "barn", 2), (2, "field", 3)] {
            let folder = root.join(format!("src/content/scripts/show/scenes/episode-{episode}"));
            fs::create_dir_all(&folder).unwrap();
            let raw = format!(
                "---\ntitle: \"{name}\"\nsceneNumber: {number}\nepisode: \"show/episode-{episode}\"\n---\n\na-One.\n"
            );
            fs::write(folder.join(format!("s{number}-{name}.mdx")), raw).unwrap();
        }
        (Sample(root.clone()), Library::open(root).unwrap())
    }

    fn outline(library: &Library) -> Vec<(u32, String, String)> {
        let scenes = library.list("show").unwrap();
        scenes
            .into_iter()
            .map(|s| (s.number, s.title, s.episode))
            .collect()
    }
    /// An order from `episode/scene` pairs, with the episodes that have a place.
    fn order(episodes: &[&str], scenes: &[(&str, &str)]) -> Order {
        let scenes = scenes
            .iter()
            .map(|(id, episode)| (id.to_string(), episode.to_string()));
        Order {
            episodes: episodes.iter().map(|id| id.to_string()).collect(),
            scenes: scenes.collect(),
        }
    }
    /// The order the files say now.
    fn order_of(library: &Library) -> Order {
        let now = library.contents("show").unwrap();
        let placed = now.episodes.into_iter().filter(|ep| ep.number.is_some());
        let scenes = now.scenes.into_iter().map(|s| (s.id, s.episode));
        Order {
            episodes: placed.map(|ep| ep.id).collect(),
            scenes: scenes.collect(),
        }
    }
    fn row(number: u32, title: &str, episode: &str) -> (u32, String, String) {
        (number, title.into(), episode.into())
    }

    #[test]
    fn a_new_series_starts_with_an_episode_and_a_film_without() {
        let (root, library) = sample("scripts");
        assert_eq!(
            library.new_script("Roof \"Dust\"", true).unwrap(),
            "roof-dust"
        );
        assert_eq!(library.new_script("A Film", false).unwrap(), "a-film");
        let names = [
            ("a-film", "A Film"),
            ("roof-dust", "Roof \"Dust\""),
            ("show", "show"),
        ];
        let names = names.map(|(id, title)| (id.to_string(), title.to_string()));
        assert_eq!(library.scripts(), names);
        assert!(library.new_script("A film!", true).is_err());

        let film = library.list("a-film").unwrap();
        assert_eq!(film.len(), 1);
        assert_eq!(film[0].id, "a-film/s1-new-scene");
        assert!(film[0].episode.is_empty() && !film[0].raw.contains("episode"));

        let order = order(
            &["episode-1"],
            &[("roof-dust/episode-1/s1-new-scene", "episode-1")],
        );
        let (scene, episode) = library.new_episode("roof-dust", order, "").unwrap();
        assert_eq!(scene, "roof-dust/episode-2/s2-new-scene");
        assert_eq!(episode, "episode-2");
        let series = library.list("roof-dust").unwrap();
        let episodes: Vec<&str> = series.iter().map(|s| s.episode.as_str()).collect();
        assert_eq!(episodes, ["episode-1", "episode-2"]);
        let folder = root.0.join("src/content/scripts/roof-dust");
        assert!(folder.join("episodes/episode-2.mdx").exists());
        // The first script is as it was
        assert_eq!(library.list("show").unwrap().len(), 3);
    }

    #[test]
    fn saving_keeps_the_first_version_of_the_day_and_refuses_a_stale_save() {
        let (root, library) = sample("save");
        let scene = library.list("show").unwrap().remove(0);
        assert_eq!(scene.id, "show/episode-1/s1-shed");
        let Saved::Yes(second) = library.save(&scene.id, &scene.raw, "\na-Two.\n").unwrap() else {
            panic!("not saved");
        };
        library.save(&scene.id, &second, "\na-Three.\n").unwrap();
        let stale = library.save(&scene.id, &scene.raw, "\na-Old.\n").unwrap();
        assert!(matches!(stale, Saved::ChangedElsewhere(now) if now.ends_with("\na-Three.\n")));

        let backup = root
            .0
            .join(".backups/scenes")
            .join(today())
            .join("show/episode-1/s1-shed.mdx");
        assert_eq!(fs::read_to_string(backup).unwrap(), scene.raw);
        // Nothing but the scenes is left in the folder
        let folder = root.0.join("src/content/scripts/show/scenes/episode-1");
        assert_eq!(fs::read_dir(folder).unwrap().count(), 2);
    }

    #[test]
    fn a_save_keeps_a_number_that_changed_meanwhile() {
        let (_root, library) = sample("number");
        let scene = library.list("show").unwrap().remove(0);
        let mut order = order_of(&library);
        order.put(&scene.id, "episode-1", None);
        library.arrange("show", &order).unwrap();
        let saved = library.save(&scene.id, &scene.raw, "\na-Two.\n").unwrap();
        assert!(matches!(saved, Saved::Yes(_)));
        let now = library.read(&scene.id).unwrap();
        assert_eq!(now.number, 2);
        assert!(now.raw.ends_with("\na-Two.\n"));
    }

    #[test]
    fn a_marked_thread_is_kept_and_can_be_put_back() {
        let (root, library) = sample("thread");
        let moment = Moment {
            scene: "show/episode-1/s1-shed".into(),
            effect: Effect::Opens,
            beat: String::new(),
            note: "Why".into(),
        };
        let new = |title| library.new_thread("show", title, None, moment.clone());
        new("Doubt & fear").unwrap();
        assert!(new("Doubt, fear").is_err());
        let threads = library.notes("show").threads;
        assert_eq!(
            (threads[0].id.as_str(), threads[0].title.as_str()),
            ("show/doubt-fear", "Doubt & fear")
        );
        assert_eq!(threads[0].scenes, std::slice::from_ref(&moment));

        let (before, after) = library
            .mark("show/doubt-fear", &Change::Remove(moment))
            .unwrap();
        assert!(library.notes("show").threads[0].scenes.is_empty());
        assert!(
            root.0
                .join(".backups/threads")
                .join(today())
                .join("show/doubt-fear.md")
                .exists()
        );
        assert!(
            library
                .put_back(&written(
                    "threads",
                    "show/doubt-fear",
                    &before,
                    Some(&after)
                ))
                .is_err()
        );
        library
            .put_back(&written(
                "threads",
                "show/doubt-fear",
                &after,
                Some(&before),
            ))
            .unwrap();
        assert_eq!(library.notes("show").threads, threads);
    }

    #[test]
    fn a_profile_can_be_made_added_to_and_put_back() {
        let (root, library) = sample("profile");
        let sort = Sort::Character;
        let (id, first) = library.new_profile("show", sort, "Vince Lou", "").unwrap();
        assert_eq!(id, "show/vince-lou");
        assert!(library.new_profile("show", sort, "Vince Lou", "").is_err());
        let path = root
            .0
            .join("src/content/scripts/show/characters/vince-lou.md");
        let quote = |text: &str| profiles::Change::Quote {
            text: text.into(),
            about: String::new(),
        };
        let (back, known) = library.edit_profile(sort, &id, &quote("Hey.")).unwrap();
        assert_eq!(back, first);
        assert_eq!(
            library.notes("show").profiles[0].sections[1].title,
            "Quotes"
        );
        assert!(
            library
                .put_back(&written("characters", &id, &back, Some(&known)))
                .is_err()
        );
        library
            .put_back(&written("characters", &id, &known, Some(&back)))
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), first);

        // Windows line endings stay
        fs::write(&path, first.replace('\n', "\r\n")).unwrap();
        let (_, next) = library.edit_profile(sort, &id, &quote("Hey.")).unwrap();
        assert!(next.ends_with("## Quotes\r\n\r\n- \"Hey.\"\r\n"));
        assert_eq!(next.matches('\n').count(), next.matches("\r\n").count());

        // Also when the file has both kinds
        let both =
            "---\r\nname: \"Vince\"\n---\r\n\r\n## Quotes\r\n\r\n- a\r\n\n## B\n\r\nText.\r\n";
        fs::write(&path, both).unwrap();
        let (_, next) = library.edit_profile(sort, &id, &quote("Hey.")).unwrap();
        assert_eq!(next, both.replace("- a\r\n", "- a\r\n- \"Hey.\"\r\n"));

        // Another device's version waits for a choice
        let name = "vince-lou.sync-conflict-20261229-071403-ABCDEFG.md";
        fs::write(
            path.with_file_name(name),
            first.clone() + "\nFrom the phone.\n",
        )
        .unwrap();
        let other = library.notes("show").profiles[0].other.clone().unwrap();
        assert_eq!(other.last().unwrap(), "From the phone.");
        library.choose_profile(sort, &id, true).unwrap();
        let notes = library.notes("show");
        assert_eq!((notes.profiles.len(), &notes.profiles[0].other), (1, &None));
        assert!(notes.spares.is_empty());
        let now = fs::read_to_string(&path).unwrap();
        assert!(now.ends_with("From the phone.\n"));

        library
            .put_back(&written("characters", &id, &now, None))
            .unwrap();
        assert!(!path.exists());
        assert!(
            root.0
                .join(".backups/deleted/show/characters/vince-lou.md")
                .exists()
        );
    }

    fn written(kind: &'static str, id: &str, known: &str, back: Option<&str>) -> [Written; 1] {
        [Written {
            kind,
            id: id.into(),
            back: back.map(str::to_string),
            known: Some(known.into()),
        }]
    }

    #[test]
    fn an_idea_is_written_down_changed_and_deleted() {
        let (root, library) = sample("idea");
        let texts = || -> Vec<String> {
            let ideas = library.notes("show").ideas.into_iter();
            ideas.map(|idea| idea.text).collect()
        };
        library.new_idea("show", "  One.\r\n\r\nMore. \n").unwrap();
        library.new_idea("show", "Two <b> {x}").unwrap();
        assert_eq!(texts(), ["Two <b> {x}", "One.\n\nMore."]);
        let two = library.notes("show").ideas[0].clone();
        library.edit_idea(&two, "Two.").unwrap();
        assert!(library.delete_idea(&two).is_err());
        let two = library.notes("show").ideas[0].clone();

        // Another device's version is an idea of its own, unless it says the same
        let folder = root.0.join("src/content/scripts/show/ideas");
        let file = |end: &str| {
            let name = two.id.replace("show/", "");
            folder.join(format!(
                "{name}.sync-conflict-20261230-07140{end}-ABCDEFG.md"
            ))
        };
        fs::write(file("1"), "Two.\n").unwrap();
        fs::write(file("2"), "Two, from the phone.\n").unwrap();
        assert_eq!(texts().len(), 3);
        let other = library.notes("show").ideas;
        let other = other.iter().find(|idea| idea.text.contains("phone"));
        let other = other.unwrap();
        library.delete_idea(other).unwrap();
        assert_eq!(texts(), ["Two.", "One.\n\nMore."]);

        let gone = library.delete_idea(&two).unwrap();
        // The other device had it too, so it is seen again rather than lost
        assert_eq!(texts(), ["Two.", "One.\n\nMore."]);
        library.put_back(&[gone]).unwrap();
        assert_eq!(texts(), ["Two.", "One.\n\nMore."]);
    }

    #[test]
    fn an_idea_goes_where_it_belongs_and_comes_back() {
        let (root, library) = sample("move-idea");
        let read = |file: &str| {
            let file = root.0.join("src/content/scripts/show").join(file);
            fs::read_to_string(file).unwrap_or_default()
        };
        let sort = Sort::Character;
        library.new_profile("show", sort, "Vince", "").unwrap();
        let thread = "---\ntitle: \"Fear\"\nnotes: >\n  Old\n  words.\nscenes: []\n---\n\nText.\n";
        fs::create_dir_all(root.0.join("src/content/scripts/show/threads")).unwrap();
        let fear = root.0.join("src/content/scripts/show/threads/fear.md");
        fs::write(&fear, thread).unwrap();
        library
            .new_idea("show", "He <sings>: \"no\".\n\nIn the bath.")
            .unwrap();
        let idea = library.notes("show").ideas[0].clone();
        let known = |id: &str| Named::Known(id.into());
        let new = |name: &str| Named::New(name.into());
        let targets = [
            (
                Target::Note(sort, known("show/vince")),
                "characters/vince.md",
            ),
            (Target::Quote(known("show/vince")), "characters/vince.md"),
            (
                Target::Note(sort, new("Aunt Lou")),
                "characters/aunt-lou.md",
            ),
            (Target::Quote(new("Aunt Lou")), "characters/aunt-lou.md"),
            (
                Target::Note(Sort::Location, new("Bath")),
                "locations/bath.md",
            ),
            (Target::Thread(known("show/fear")), "threads/fear.md"),
            (Target::Thread(new("Baths")), "threads/baths.md"),
            (Target::Scene(new("The bath")), "scenes/the-bath.mdx"),
        ];
        for (target, file) in targets {
            let before = read(file);
            let scenes = library.list("show").unwrap();
            let done = library
                .move_idea("show", &idea, target.clone(), order_of(&library))
                .unwrap();
            assert!(
                read(file).contains("In the bath."),
                "{target:?}: {}",
                read(file)
            );
            let notes = library.notes("show");
            assert!(notes.ideas.is_empty() && notes.problems.is_empty());
            library.put_back(&done).unwrap();
            assert_eq!(read(file), before);
            assert_eq!(library.notes("show").ideas, std::slice::from_ref(&idea));
            assert_eq!(library.list("show").unwrap(), scenes);
        }

        // In a scene that is there already it is a note
        let shed = "show/episode-1/s1-shed";
        let to = Target::Scene(known(shed));
        let done = library.move_idea("show", &idea, to, Order::default());
        let notes = library.notes("show");
        assert!(notes.ideas.is_empty());
        assert_eq!(notes.on_scenes[0].text, idea.text);
        assert_eq!(notes.on_scenes[0].scene.as_deref(), Some(shed));
        library.put_back(&done.unwrap()).unwrap();
        assert!(library.notes("show").on_scenes.is_empty());

        // What it says there
        let to = Target::Thread(known("show/fear"));
        let done = library.move_idea("show", &idea, to, Order::default());
        let threads = library.notes("show").threads;
        assert_eq!(threads[0].notes, format!("Old words.\n\n{}", idea.text));
        assert!(read("threads/fear.md").ends_with("---\n\nText.\n"));
        library.put_back(&done.unwrap()).unwrap();
        let to = Target::Thread(new("Fear"));
        let taken = library.move_idea("show", &idea, to, Order::default());
        assert!(taken.is_err());
        assert_eq!(library.notes("show").ideas, std::slice::from_ref(&idea));

        // Not when it was written on since
        let to = Target::Quote(known("show/vince"));
        let done = library.move_idea("show", &idea, to, Order::default());
        let change = profiles::Change::Other {
            label: "Town".into(),
            text: "Leeds".into(),
        };
        library.edit_profile(sort, "show/vince", &change).unwrap();
        assert!(library.put_back(&done.unwrap()).is_err());
        assert!(library.notes("show").ideas.is_empty());
    }

    #[test]
    fn a_note_on_a_scene_stays_out_of_the_script() {
        let (root, library) = sample("note");
        let shed = "show/episode-1/s1-shed";
        let before = library.read(shed).unwrap().raw;
        let spot = Spot {
            words: "He: \"no\"\n<two> 'lines'".into(),
            before: "\\ and {then}\n".into(),
        };
        library.new_note(shed, None, "All of it.\r\n").unwrap();
        let text = "---\nscene: not this\n---\nWhy?";
        library.new_note(shed, Some(&spot), text).unwrap();
        let notes = library.notes("show").on_scenes;
        assert_eq!(notes.len(), 2);
        assert_eq!(
            (&notes[0].spot, notes[0].text.as_str()),
            (&Some(spot), text)
        );
        assert_eq!(
            (&notes[1].spot, notes[1].text.as_str()),
            (&None, "All of it.")
        );
        assert!(notes.iter().all(|note| note.scene.as_deref() == Some(shed)));
        assert_eq!(library.read(shed).unwrap().raw, before);

        // Another text is about the same words
        library.edit_idea(&notes[0], "Because.").unwrap();
        assert!(library.delete_idea(&notes[0]).is_err());
        let now = library.notes("show").on_scenes;
        assert_eq!(now[0].text, "Because.");
        assert_eq!(now[0].spot, notes[0].spot);
        let gone = library.delete_idea(&now[0]).unwrap();
        assert_eq!(library.notes("show").on_scenes, notes[1..]);
        library.put_back(&[gone]).unwrap();
        assert_eq!(library.notes("show").on_scenes, now);

        // A file that doesn't say which scene it is about is reported
        let stray = root.0.join("src/content/scripts/show/notes/stray.md");
        fs::write(stray, "Hello\n").unwrap();
        assert_eq!(library.notes("show").problems.len(), 1);
        assert_eq!(library.notes("show").on_scenes, now);
    }

    #[test]
    fn a_name_changes_everywhere_and_comes_back() {
        let (root, library) = sample("everywhere");
        let folder = root.0.join("src/content/scripts/show");
        let shed = folder.join("scenes/episode-1/s1-shed.mdx");
        let raw = fs::read_to_string(&shed).unwrap();
        let raw = raw.replace("\"shed\"", "\"Bob's shed\"");
        let raw = raw.replace(
            "a-One.",
            "s-INT. BOB'S SHED\n\nc-BOB\nd-Bob  Hope?\n\na-Bob.",
        );
        fs::write(&shed, raw).unwrap();
        for (file, text) in [
            ("about.mdx", "---\ntitle: \"Show\"\nlogline: Bob!\n---\r\n"),
            ("characters/bob.md", "---\nname: \"Bob\"\n---\n\nBob.\r\n"),
            ("plots/a.mdx", "---\ntitle: Bob\nplotLevel: \"A\"\n---\n"),
        ] {
            let file = folder.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        let id = "show/episode-1/s1-shed";
        let spot = Spot {
            words: "BOB\nBob".into(),
            before: "".into(),
        };
        library.new_note(id, Some(&spot), "Bob?").unwrap();
        let all = || library.everything("show");
        let before = all();
        assert_eq!(before.len(), 7);

        let text = blocks::parse(split_file(&library.read(id).unwrap().raw).1, From::File);
        let words = search::Words::exactly("Bob").unwrap();
        let hits = search::in_scene(&words, id, &text.blocks);
        let mut change = Everywhere {
            rename: Rename::new("Bob", "Al").unwrap(),
            except: vec![hits[3].place.clone()],
            kinds: vec![ABOUT, "scenes", "characters"],
        };
        let done = library.rename_everywhere("show", &change).unwrap();
        assert_eq!((done.in_script, done.elsewhere), (3, 4));
        let raw = library.read(id).unwrap().raw;
        assert!(raw.contains("title: \"Al's shed\""));
        assert!(raw.ends_with("s-INT. AL'S SHED\n\nc-AL\nd-Al Hope?\n\na-Bob.\n"));
        assert_eq!(library.notes("show").profiles[0].name, "Al");
        let note = &library.notes("show").on_scenes[0];
        assert_eq!(note.text, "Bob?");
        assert_eq!(note.spot.as_ref().unwrap().words, "AL\nAl");
        let plot = |text: &&Text| text.kind == "plots";
        assert_eq!(all().iter().find(plot), before.iter().find(plot));
        library.put_back(&done.files).unwrap();
        assert_eq!(all(), before);

        // A name that would make a file unreadable changes nothing at all
        change.rename = Rename::new("Bob", "Al: x").unwrap();
        change.kinds.push("plots");
        assert!(library.rename_everywhere("show", &change).is_err());
        assert_eq!(all(), before);
    }

    /// Renaming someone in the real script and back gives the same files.
    #[test]
    fn a_name_in_the_real_script_changes_and_comes_back() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let library = Library::open(root).unwrap();
        for text in library.everything("her-majestys-displeasure") {
            let there = Rename::new("Nigel", "Zebedee").unwrap();
            let back = Rename::new("Zebedee", "Nigel").unwrap();
            let (now, count) = there.in_file(text.kind, &text.raw);
            assert!(search::still_reads(&text.raw, &now), "{}", text.id);
            assert_eq!(back.in_file(text.kind, &now), (text.raw.clone(), count));
            if text.kind == "scenes" {
                let (_, body) = split_file(&text.raw);
                let mut lines = parse(body, From::File);
                there.in_blocks(&text.id, &mut lines.blocks, &[]);
                back.in_blocks(&text.id, &mut lines.blocks, &[]);
                assert_eq!(write(&lines.blocks, &lines.tail), body, "{}", text.id);
            }
        }
    }

    #[test]
    fn a_second_version_of_a_scene_waits_for_a_choice() {
        let (root, library) = sample("spare");
        let id = "show/episode-1/s1-shed";
        let spare = |text: &str| {
            let raw = library.read(id).unwrap().raw;
            let raw = split_file(&raw).0.to_string() + text;
            let name = "s1-shed.sync-conflict-20261229-071403-ABCDEFG.mdx";
            fs::write(library.file(id).with_file_name(name), raw).unwrap();
        };
        let before = library.list("show").unwrap();
        assert!(!library.has_spare(id));
        spare("s-INT. SHED - DAY\n\na-From the phone.\n");
        assert!(library.has_spare(id));
        assert_eq!(library.list("show").unwrap(), before);

        library.choose(id, false).unwrap();
        assert!(!library.has_spare(id));
        assert_eq!(library.list("show").unwrap(), before);

        spare("s-INT. SHED - DAY\n\na-From the phone.\n");
        library.choose(id, true).unwrap();
        assert!(!library.has_spare(id));
        assert!(
            library
                .read(id)
                .unwrap()
                .raw
                .ends_with("a-From the phone.\n")
        );
        let kept = root.0.join(".backups/versions").join(today()).join(id);
        assert!(fs::read_dir(kept).unwrap().count() >= 2);
    }

    #[test]
    fn a_new_scene_pushes_the_later_ones_down() {
        let (_root, library) = sample("add");
        let now = order_of(&library);
        let before = now.next("show/episode-1/s1-shed");
        assert_eq!(before.as_deref(), Some("show/episode-1/s2-barn"));
        let add = |order, title, heading| {
            library.add_scene(
                "show",
                order,
                "episode-1",
                before.as_deref(),
                title,
                heading,
            )
        };
        let id = add(now, "Paul's “Idea”", "ext. farm - night").unwrap();
        assert_eq!(id, "show/episode-1/s2-pauls-idea");
        assert_eq!(
            outline(&library),
            [
                row(1, "shed", "episode-1"),
                row(2, "Paul's “Idea”", "episode-1"),
                row(3, "barn", "episode-1"),
                row(4, "field", "episode-2"),
            ]
        );
        let raw = library.read_raw(&id).unwrap();
        assert!(
            raw.contains("timeOfDay: \"NIGHT\"\nintOrExt: \"EXT\""),
            "{raw}"
        );
        assert!(raw.ends_with("---\ns-EXT. FARM - NIGHT\n"), "{raw}");
        // The same name again gets a file of its own
        let mut now = order_of(&library);
        now.scenes.retain(|(other, _)| *other != id);
        let again = add(now, "Paul's idea", "").unwrap();
        assert_eq!(again, "show/episode-1/s2-pauls-idea-2");
    }

    #[test]
    fn a_scene_moves_to_another_episode_without_a_new_file_name() {
        let (_root, library) = sample("move");
        let mut order = order_of(&library);
        order.put("show/episode-1/s1-shed", "episode-2", None);
        library.arrange("show", &order).unwrap();
        assert_eq!(
            outline(&library),
            [
                row(1, "barn", "episode-1"),
                row(2, "field", "episode-2"),
                row(3, "shed", "episode-2")
            ]
        );
        assert_eq!(
            library.list("show").unwrap()[2].id,
            "show/episode-1/s1-shed"
        );
    }

    #[test]
    fn a_scene_goes_before_another_or_to_the_end_of_an_episode() {
        let all = order(
            &["1", "2"],
            &[("a", "1"), ("b", "1"), ("c", "2"), ("d", "2")],
        );
        let put = |id, episode, before| {
            let mut order = all.clone();
            order.put(id, episode, before);
            let numbered = order.numbered().into_iter();
            let words = numbered.map(|(number, id, episode)| format!("{number}{id}{episode}"));
            words.collect::<Vec<_>>().join(" ")
        };
        assert_eq!(put("d", "1", Some("b")), "1a1 2d1 3b1 4c2");
        assert_eq!(put("a", "1", None), "1b1 2a1 3c2 4d2");
        assert_eq!(put("a", "2", None), "1b1 2c2 3d2 4a2");
        assert_eq!(put("c", "2", Some("d")), "1a1 2b1 3c2 4d2");
        // Those without a place are counted apart
        assert_eq!(put("b", "x", None), "1a1 2c2 3d2 1bx");
    }

    #[test]
    fn a_scene_is_written_first_and_placed_later() {
        let (_root, library) = sample("unplaced");
        let before = library.list("show").unwrap();
        let add = |title| {
            let now = order_of(&library);
            library.add_scene("show", now, UNPLACED, None, title, "int. bar - night")
        };
        let (bar, _) = (add("Bar").unwrap(), add("Dinner").unwrap());
        assert_eq!(bar, "show/bar");
        assert_eq!(
            outline(&library)[3..],
            [row(1, "Bar", UNPLACED), row(2, "Dinner", UNPLACED)]
        );
        // The script itself is as it was
        assert_eq!(library.list("show").unwrap()[..3], before);
        let raw = library.read_raw(&bar).unwrap();
        assert!(raw.contains("\nunplaced: 1\n"), "{raw}");
        assert!(!raw.contains("sceneNumber") && !raw.contains("episode"));

        let mut now = order_of(&library);
        now.put(&bar, "episode-2", Some("show/episode-2/s3-field"));
        library.arrange("show", &now).unwrap();
        assert_eq!(
            outline(&library),
            [
                row(1, "shed", "episode-1"),
                row(2, "barn", "episode-1"),
                row(3, "Bar", "episode-2"),
                row(4, "field", "episode-2"),
                row(1, "Dinner", UNPLACED),
            ]
        );
        let placed = library.read_raw(&bar).unwrap();
        assert!(
            placed.contains("\nsceneNumber: 3\n") && !placed.contains("unplaced"),
            "{placed}"
        );
        // Without its place it is what it was
        now.put(&bar, UNPLACED, Some("show/dinner"));
        library.arrange("show", &now).unwrap();
        assert_eq!(library.read_raw(&bar).unwrap(), raw);
        assert_eq!(library.list("show").unwrap()[..3], before);
    }

    #[test]
    fn a_film_has_unplaced_scenes_too() {
        let (_root, library) = sample("film");
        library.new_script("Film", false).unwrap();
        let now = order(&[], &[("film/s1-new-scene", "")]);
        let id = library.add_scene("film", now, UNPLACED, None, "Bar", "");
        let film = library.contents("film").unwrap();
        assert!(film.film && film.episodes.is_empty());
        assert_eq!(film.scenes[0].episode, "");
        assert_eq!(film.scenes[1].episode, UNPLACED);
        let now = order(&[], &[(&id.unwrap(), ""), ("film/s1-new-scene", "")]);
        library.arrange("film", &now).unwrap();
        let film = library.contents("film").unwrap();
        assert!(film.scenes.iter().all(|scene| scene.episode.is_empty()));
        assert_eq!(film.scenes[0].title, "Bar");
    }

    #[test]
    fn an_episode_is_written_first_and_placed_later() {
        let (root, library) = sample("episodes");
        let folder = root.0.join("src/content/scripts/show/episodes");
        let names = || -> Vec<String> {
            let now = library.contents("show").unwrap();
            now.episodes.iter().map(Episode::full_name).collect()
        };
        // An older file with Windows line endings keeps them
        fs::create_dir_all(&folder).unwrap();
        let old = "---\r\ntitle: \"The Field\"\r\nepisodeNumber: 2\r\nstatus: draft\r\n---\r\n\r\nNotes.\r\n";
        fs::write(folder.join("episode-2.mdx"), old).unwrap();
        let before = library.list("show").unwrap();

        let made = library.new_episode("show", order_of(&library), "The Thailand one");
        let (scene, id) = made.unwrap();
        assert_eq!(id, "the-thailand-one");
        assert_eq!(scene, "show/the-thailand-one/new-scene");
        assert_eq!(
            names(),
            ["Episode 1", "Episode 2: The Field", "The Thailand one"]
        );
        assert_eq!(library.list("show").unwrap()[..3], before);
        assert_eq!(outline(&library)[3], row(1, NEW_SCENE, &id));

        // It becomes episode 2, and its scene comes before those of the later one
        let mut now = order_of(&library);
        now.put_episode(&id, &EpisodePlace::Before("episode-2".into()));
        library.arrange("show", &now).unwrap();
        assert_eq!(
            names(),
            [
                "Episode 1",
                "Episode 2: The Thailand one",
                "Episode 3: The Field"
            ]
        );
        assert_eq!(
            outline(&library)[2..],
            [row(3, NEW_SCENE, &id), row(4, "field", "episode-2")]
        );
        let field = fs::read_to_string(folder.join("episode-2.mdx")).unwrap();
        assert_eq!(field, old.replace("Number: 2", "Number: 3"));

        // One without a title is called by its number, also when that changes
        now.put_episode("episode-1", &EpisodePlace::Last);
        library.arrange("show", &now).unwrap();
        assert_eq!(names()[2], "Episode 3");
        let first = fs::read_to_string(folder.join("episode-1.mdx")).unwrap();
        assert!(first.contains("title: \"Episode 3\""), "{first}");
        now.put_episode("episode-1", &EpisodePlace::None);
        library.arrange("show", &now).unwrap();
        assert_eq!(names()[2], UNTITLED_EPISODE);
        // The next new one doesn't take the name of one that is there
        let next = library.new_episode("show", order_of(&library), "").unwrap();
        assert_eq!(next.1, "episode-3");
        let next = library.new_episode("show", order_of(&library), "").unwrap();
        assert_eq!(next.1, "episode-4");
    }

    #[test]
    fn an_empty_episode_can_go_and_come_back() {
        let (_root, library) = sample("empty");
        let made = library.new_episode("show", order_of(&library), "Later");
        let (scene, id) = made.unwrap();
        library.delete(&scene).unwrap();
        let there = || {
            let now = library.contents("show").unwrap();
            now.episodes.iter().any(|episode| episode.title == "Later")
        };
        assert!(there());
        library.delete_episode("show", &id).unwrap();
        assert!(!there());
        library.restore_episode("show", &id).unwrap();
        assert!(there());
    }

    #[test]
    fn a_deleted_scene_comes_back_whole() {
        let (_root, library) = sample("delete");
        let before = library.list("show").unwrap();
        library.delete(&before[1].id).unwrap();
        assert_eq!(library.list("show").unwrap().len(), 2);
        library.restore(&before[1].id).unwrap();
        assert_eq!(library.list("show").unwrap(), before);
    }

    #[test]
    fn a_new_title_changes_only_its_line() {
        let (_root, library) = sample("title");
        let before = library.list("show").unwrap().remove(0);
        library.rename(&before.id, "The \"Shed\"").unwrap();
        let after = library.list("show").unwrap().remove(0);
        assert_eq!(after.title, "The \"Shed\"");
        assert_eq!(
            after.raw,
            before.raw.replace("\"shed\"", r#""The \"Shed\"""#)
        );
    }

    fn real() -> Vec<SceneFile> {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let scenes = Library::open(root)
            .unwrap()
            .list("her-majestys-displeasure")
            .unwrap();
        assert!(scenes.len() > 80, "only {} scenes found", scenes.len());
        scenes
    }

    #[test]
    fn every_real_scene_is_written_back_exactly_as_it_was() {
        for scene in real() {
            let (front, body) = split_file(&scene.raw);
            assert!(
                !front.is_empty() && scene.number > 0 && !scene.episode.is_empty(),
                "{}",
                scene.id
            );
            let text = parse(body, From::File);
            assert!(!text.blocks.is_empty(), "{}", scene.id);
            assert_eq!(write(&text.blocks, &text.tail), body, "{}", scene.id);
        }
    }

    #[test]
    fn numbering_the_real_scenes_again_changes_nothing() {
        let (root, copy) = sample("real");
        let project = "her-majestys-displeasure";
        let own = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../src/content/scripts");
        let to = root.0.join("src/content/scripts");
        let mut cp = std::process::Command::new("cp");
        let copied = cp.arg("-r").arg(own.join(project)).arg(to).status();
        assert!(copied.unwrap().success());
        let now = copy.contents(project).unwrap();
        let names: Vec<String> = now.episodes.iter().map(Episode::full_name).collect();
        assert_eq!(names.len(), 6);
        assert_eq!(names[2], "Episode 3: The Firestorm");
        let order = Order {
            episodes: now.episodes.iter().map(|ep| ep.id.clone()).collect(),
            scenes: now
                .scenes
                .iter()
                .map(|s| (s.id.clone(), s.episode.clone()))
                .collect(),
        };
        copy.arrange(project, &order).unwrap();
        let written = root.0.join(".backups");
        assert!(!written.exists(), "some files were written");
    }

    #[test]
    fn an_edit_changes_only_its_line_in_every_real_scene() {
        for scene in real() {
            let body = split_file(&scene.raw).1;
            let mut text = parse(body, From::File);
            let Some(block) = text.blocks.iter_mut().find(|b| b.kind == Kind::Dialogue) else {
                continue;
            };
            block.text = "Something new.".into();
            let after = write(&text.blocks, &text.tail);
            assert_eq!(after.lines().count(), body.lines().count(), "{}", scene.id);
            let changed = after
                .lines()
                .zip(body.lines())
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(changed, 1, "{}", scene.id);
        }
    }
}
