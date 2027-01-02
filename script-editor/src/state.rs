//! What the window knows, and everything it can do with it.

use std::collections::BTreeMap;
use std::mem::discriminant;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Result;
use dioxus::document::Eval;
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::task::spawn_blocking;
use tokio::time::{sleep, timeout};

use crate::blocks::{self, Block, From, Kind, Source};
use crate::files::{
    Episode, EpisodePlace, Everywhere, Library, NEW_SCENE, Named, Order, Saved, SceneFile, Target,
    UNPLACED, Written,
};
use crate::insight::{self, Idea, Insight, Moment, Notes, Parts, SceneLines, Spot, Voice};
use crate::pages::{self, Part};
use crate::profiles::{self, Change as Addition, Profile, Sort};
use crate::search::{self, GROUPS, Hit, Place, Rename, Text, Words};
use crate::threads::Change;

const SAVE_DELAY: Duration = Duration::from_millis(700);
const RETRY_DELAY: Duration = Duration::from_secs(4);
const DRAFT_DELAY: Duration = Duration::from_millis(300);

/// A line as the typing area knows it. `from` is a place in [`Scene::sources`].
#[derive(Serialize, Deserialize)]
struct Line {
    kind: Kind,
    text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    from: Option<usize>,
}

/// What the typing area says.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum FromPage {
    Ready,
    Changed {
        id: String,
        lines: Vec<Line>,
    },
    At(At),
    /// Asks for the notes on a scene, to write one on these words or on all of it.
    Note {
        id: String,
        spot: Option<Spot>,
    },
    /// The phone went to words that a note is about, which the shelf covers.
    Uncover,
    Paste(String),
    Save,
    Pdf,
    Escape,
    /// Opens the search, for the selected words if there are any.
    Find(Option<String>),
    /// The app is in front again.
    Returned,
}

/// Where the cursor is.
#[derive(Clone, PartialEq, Deserialize)]
pub struct At {
    pub id: String,
    pub kind: Kind,
    /// The line of the scene, counted from 0.
    line: usize,
}

pub struct Scene {
    pub file: SceneFile,
    blocks: Vec<Block>,
    tail: String,
    /// Every line that came from the file. Only added to, because undo can bring back
    /// lines from before the file changed.
    sources: Vec<Source>,
    /// Counts the changes, so a save waits for a pause in the typing.
    edits: u64,
    waiting: bool,
    saving: bool,
    error: Option<String>,
    /// The file as it is now, when its text was also changed somewhere else.
    pub conflict: Option<String>,
    spare: bool,
}

impl Scene {
    fn as_lines(&self) -> SceneLines<'_> {
        SceneLines {
            id: &self.file.id,
            number: self.file.number,
            episode: &self.file.episode,
            blocks: &self.blocks,
        }
    }

    fn new(file: SceneFile) -> Scene {
        let mut scene = Scene {
            file: SceneFile {
                raw: String::new(),
                ..file.clone()
            },
            blocks: Vec::new(),
            tail: String::new(),
            sources: Vec::new(),
            edits: 0,
            waiting: false,
            saving: false,
            error: None,
            conflict: None,
            spare: false,
        };
        scene.take(file);
        scene
    }

    /// Starts again from what the file says.
    fn take(&mut self, file: SceneFile) {
        let text = blocks::parse(blocks::split_file(&file.raw).1, From::File);
        self.sources
            .extend(text.blocks.iter().filter_map(|block| block.source.clone()));
        self.blocks = text.blocks;
        self.tail = text.tail;
        self.file = file;
        self.waiting = false;
        self.error = None;
        self.conflict = None;
    }

    fn lines(&self) -> Vec<Line> {
        let lines = self.blocks.iter().map(|block| Line {
            kind: block.kind,
            text: block.text.clone(),
            from: block
                .source
                .as_ref()
                .and_then(|source| self.sources.iter().rposition(|s| s == source)),
        });
        lines.collect()
    }

    fn set_lines(&mut self, lines: Vec<Line>) {
        let blocks = lines.into_iter().map(|line| Block {
            kind: line.kind,
            text: line.text,
            source: line.from.and_then(|from| self.sources.get(from).cloned()),
        });
        self.blocks = blocks.collect();
    }

    fn body(&self) -> String {
        blocks::write(&self.blocks, &self.tail)
    }
    fn unsaved(&self) -> bool {
        self.body() != blocks::split_file(&self.file.raw).1
    }
    /// Has words the file doesn't, or may be about to.
    fn busy(&self) -> bool {
        self.saving || self.waiting || self.conflict.is_some() || self.unsaved()
    }
}

/// The part of a scene the bar and the lists show. Typing doesn't change it.
#[derive(Clone, PartialEq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub number: u32,
    pub episode: String,
    pub conflict: bool,
    /// Another device has a different text for it.
    pub spare: bool,
    /// How many notes there are on it.
    pub notes: usize,
}

#[derive(Clone, PartialEq)]
pub struct Notice {
    pub text: String,
    pub undo: Option<Undo>,
}

#[derive(Clone, PartialEq)]
pub enum Undo {
    Scenes(EarlierOrder),
    Files(Vec<Written>),
}

#[derive(Clone, PartialEq)]
enum Deleted {
    Scene(String),
    Episode(String),
}

/// How to go back to an earlier order of the scenes and episodes.
#[derive(Clone, PartialEq)]
pub struct EarlierOrder {
    order: Order,
    /// Every episode there was, also without a place.
    known: Vec<String>,
    /// What was deleted, to bring back.
    restore: Option<Deleted>,
    /// The message of the delete before this one, to show again after undoing this one.
    earlier: Option<Box<Notice>>,
}

/// The form that says what a scene does to a thread.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Marking {
    pub scene: String,
    /// The thread, when it is already chosen.
    pub thread: Option<String>,
    /// What to change, or nothing to add something new.
    pub was: Option<Moment>,
}
impl Marking {
    /// The start of the names of the drafts of this form.
    pub fn form(&self) -> String {
        format!("thread\n{}\n", json!(self))
    }
}

/// Which thread to mark.
pub enum Mark {
    Known(String),
    /// A new one with this title, for the character with this file.
    New(String, Option<String>),
}

/// What is on the shelf.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Topic {
    Profiles(Sort),
    /// The notes on a scene.
    Scene {
        scene: String,
    },
    Ideas,
}
impl Topic {
    /// Where an idea or a note is found.
    pub fn of(idea: &Idea) -> Topic {
        match idea.scene.clone() {
            Some(scene) => Topic::Scene { scene },
            None => Topic::Ideas,
        }
    }

    fn folder(&self) -> &'static str {
        match self {
            Topic::Profiles(sort) => sort.folder(),
            Topic::Scene { .. } => "notes",
            Topic::Ideas => "ideas",
        }
    }

    /// The start of the names of the drafts of the form for something new.
    pub fn new_form(&self, project: &str) -> String {
        let list = match self {
            Topic::Scene { scene } => scene,
            _ => project,
        };
        Adding::Idea.form(self, list)
    }
}

/// The characters, the locations, the ideas or the notes on a scene, opened beside the script
/// or over it on a phone.
#[derive(Clone, PartialEq)]
pub struct Shelf {
    pub topic: Topic,
    /// The words that the new note on a scene is about.
    pub spot: Option<Spot>,
    /// The profile, the idea or the note that is open, or nothing for the list.
    pub open: Option<String>,
    pub adding: Option<Adding>,
    pub done: Option<Done>,
}

/// What was just written in a profile, or done with an idea.
#[derive(Clone, PartialEq)]
pub struct Done {
    pub text: String,
    /// The section it can be seen in.
    pub section: Option<String>,
    pub undo: Undo,
}

/// The form that is open in the shelf.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum Adding {
    /// A new profile, with the name if it is known already.
    Profile(String),
    Quote,
    Note,
    Relationship,
    /// A fact, with its key if it is chosen already.
    Detail(Option<String>),
    /// All the text of one section.
    Section(String),
    /// A new idea or note. Its box is always in the list.
    Idea,
    /// Another text for an idea or a note.
    Rewrite,
    Move(Goal),
}

/// The kinds of places an idea can go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Goal {
    Character,
    Location,
    Thread,
    Scene,
}
impl Adding {
    /// The start of the names of the drafts of this form, for a profile or an idea, or for a
    /// new one in a script. The parts end in a line break, which none of them has inside.
    pub fn form(&self, topic: &Topic, id: &str) -> String {
        let form = match self {
            Adding::Profile(name) => format!("new\n{name}"),
            Adding::Quote => "quote".into(),
            Adding::Note => "note".into(),
            Adding::Relationship => "relationship".into(),
            Adding::Detail(_) => "detail".into(),
            Adding::Section(title) => format!("section\n{title}"),
            Adding::Idea => "new".into(),
            Adding::Rewrite => "text".into(),
            Adding::Move(goal) => format!("move\n{goal:?}"),
        };
        format!("{}{form}\n", forms_of(topic, id))
    }
}

/// The start of the names of the drafts of every form for a profile, an idea or a note.
fn forms_of(topic: &Topic, id: &str) -> String {
    format!("{}\n{id}\n", topic.folder())
}

/// Words typed in forms that aren't added yet, by form and box, with the form that is open.
/// They are in a file, because Android can end the app at any time.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Drafts {
    texts: BTreeMap<String, String>,
    /// The script, and the form that is open in the shelf with its profile.
    shelf: Option<(String, Topic, Option<String>, Adding)>,
    /// The script, and the form about a thread.
    marking: Option<(String, Marking)>,
    /// Whether the panel with the threads is open over the script.
    beside: bool,
}
impl Drafts {
    fn read() -> Drafts {
        let text = std::fs::read_to_string(own_file("drafts")).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn has(&self, form: &str) -> bool {
        self.texts.keys().any(|key| key.starts_with(form))
    }

    /// The form that was open in the shelf, if something was typed in it.
    fn open_shelf(&self, open: &str, notes: &Notes) -> Option<Shelf> {
        let (project, topic, id, adding) = self.shelf.clone()?;
        let there = match (&id, &topic) {
            (Some(id), Topic::Profiles(sort)) => {
                let mut profiles = notes.profiles.iter();
                profiles.any(|p| p.sort == *sort && p.id == *id)
            }
            (Some(id), topic) => notes.written_down(topic).any(|idea| idea.id == *id),
            (None, _) => matches!(adding, Adding::Profile(_) | Adding::Idea),
        };
        let form = match &id {
            None if adding == Adding::Idea => topic.new_form(&project),
            id => adding.form(&topic, id.as_ref().unwrap_or(&project)),
        };
        (project == open && there && self.has(&form)).then_some(Shelf {
            spot: kept_spot(&self.texts, &form),
            topic,
            open: id,
            adding: Some(adding).filter(|adding| *adding != Adding::Idea),
            done: None,
        })
    }

    fn open_marking(&self, open: &str) -> Option<Marking> {
        let (project, marking) = self.marking.clone()?;
        (project == open && self.has(&marking.form())).then_some(marking)
    }
}

impl Notes {
    /// The ideas, or the notes on a scene.
    pub fn written_down<'a>(&'a self, topic: &'a Topic) -> impl Iterator<Item = &'a Idea> {
        let all = match topic {
            Topic::Profiles(_) => &[],
            Topic::Scene { .. } => self.on_scenes.as_slice(),
            Topic::Ideas => self.ideas.as_slice(),
        };
        all.iter().filter(move |idea| Topic::of(idea) == *topic)
    }
}

/// The words that a note that isn't added yet is about.
fn kept_spot(drafts: &BTreeMap<String, String>, form: &str) -> Option<Spot> {
    serde_json::from_str(drafts.get(&format!("{form}spot"))?).ok()
}

/// The search that is open.
#[derive(Clone, PartialEq)]
pub struct Search {
    pub words: String,
    /// Whether the words get others in their place.
    pub replacing: bool,
    pub new: String,
    /// Which of the places in the scenes was gone to last.
    pub now: Option<usize>,
    /// The places that keep the words, and the groups of files that do.
    pub except: Vec<Place>,
    pub except_groups: Vec<&'static str>,
    /// While the files are being changed.
    pub busy: bool,
    /// Counts how often it was opened, for a new box each time.
    pub opened: usize,
}
impl Search {
    pub fn wanted(&self) -> Option<Words> {
        if self.replacing {
            Words::exactly(&self.words)
        } else {
            Words::like(&self.words)
        }
    }
}

/// What opens over the script. On a computer only the scripts and the
/// copies do: the rest is always there.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drawer {
    Scripts,
    /// Copies for a table read.
    Copies,
    Scenes,
    Beside,
    Search,
}

/// What the panel beside the page shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Who speaks in the scene, and its threads.
    Scene,
    /// What is written down about how someone talks.
    Quotes,
    /// Everything someone says in the script.
    Lines,
}

/// A small form in the script.
#[derive(Clone, PartialEq)]
pub enum Form {
    AddAfter(String),
    Rename(String),
    RenameEpisode(String),
    /// A scene or an episode without a place, in the list of scenes.
    NewUnplaced,
    NewUnplacedEpisode,
}

/// What is being moved.
#[derive(Clone, PartialEq)]
pub enum Moving {
    Scene(String),
    Episode(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Health {
    Saved,
    Busy,
    Problem,
}

#[derive(Clone, Copy)]
pub struct App {
    library: CopyValue<Library>,
    pub project: Signal<String>,
    page: CopyValue<Option<Eval>>,
    pub title: Signal<String>,
    /// Every script with its title, as they were when the list was opened.
    pub scripts: Signal<Vec<(String, String)>>,
    pub scenes: Signal<Vec<Scene>>,
    /// Whether the script has no episodes.
    pub film: Signal<bool>,
    pub episodes: Signal<Vec<Episode>>,
    /// The episode in view, [`UNPLACED`], or nothing for everything that has a place.
    pub view: Signal<String>,
    pub at: Signal<Option<At>>,
    pub notes: Signal<Notes>,
    pub notice: Signal<Option<Notice>>,
    pub form: Signal<Option<Form>>,
    pub moving: Signal<Option<Moving>>,
    pub marking: Signal<Option<Marking>>,
    pub drawer: Signal<Option<Drawer>>,
    pub tab: Signal<Tab>,
    /// Who the quotes and the lines are of, or nothing for whoever is speaking at the cursor.
    pub whose: Signal<Option<String>>,
    pub shelf: Signal<Option<Shelf>>,
    pub search: Signal<Option<Search>>,
    /// Every file of the script, while the search is open.
    pub texts: Signal<Vec<Text>>,
    /// Words typed in forms that aren't added yet.
    drafts: CopyValue<BTreeMap<String, String>>,
    drafts_waiting: CopyValue<bool>,
    /// What the file with the drafts says.
    drafts_written: CopyValue<String>,
}

/// Runs work that belongs to the window. Work started with `spawn` ends when the button or
/// form it was started from disappears.
fn run(work: impl Future<Output = ()> + 'static) {
    dioxus::core::spawn_forever(work);
}

/// Whether a scene is part of what is in view.
pub fn in_view(episodes: &[Episode], view: &str, episode: &str) -> bool {
    if view.is_empty() {
        has_place(episodes, episode)
    } else {
        view == episode
    }
}

/// Whether the scenes of this episode count as part of the script.
pub fn has_place(episodes: &[Episode], episode: &str) -> bool {
    let number = |other: &Episode| other.id == episode && other.number.is_some();
    episode.is_empty() || episodes.iter().any(number)
}

/// The view, or the start of the script when there is nothing of that name any more.
fn view_or_first(view: Option<String>, episodes: &[Episode], scenes: &[Scene]) -> String {
    let is_there = |view: &String| {
        view.is_empty()
            || episodes.iter().any(|episode| episode.id == *view)
            || scenes.iter().any(|scene| scene.file.episode == *view)
    };
    let first = || scenes.first().map(|scene| scene.file.episode.clone());
    view.filter(is_there).or_else(first).unwrap_or_default()
}

#[cfg(target_os = "android")]
use crate::window::{downloads, folder};
#[cfg(not(target_os = "android"))]
fn folder() -> PathBuf {
    home().join("Projects/wReady")
}
#[cfg(not(target_os = "android"))]
fn downloads() -> PathBuf {
    home().join("Downloads")
}
#[cfg(not(target_os = "android"))]
fn home() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}
fn variable(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Which script was open, and the episode and the scene in each.
#[derive(Default, Serialize, Deserialize)]
struct Places {
    open: String,
    places: BTreeMap<String, (String, String)>,
}
impl Places {
    fn read() -> Places {
        let text = std::fs::read_to_string(own_file("last-place")).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }
}

/// A file the app keeps for itself on this device.
fn own_file(name: &str) -> PathBuf {
    #[cfg(target_os = "android")]
    return folder().join(format!(".{name}"));
    #[cfg(not(target_os = "android"))]
    variable("XDG_STATE_HOME")
        .unwrap_or_else(|| home().join(".local/state"))
        .join("wready-script")
        .join(name)
}

/// Writes next to the file and then renames, so ending the app halfway leaves the earlier one.
fn write_own(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let half = path.with_extension("new");
    std::fs::write(&half, text)?;
    std::fs::rename(&half, path)
}

/// A script as it is in its files, opened where it was left.
struct Opened {
    title: String,
    film: bool,
    episodes: Vec<Episode>,
    scenes: Vec<Scene>,
    view: String,
    at: Option<At>,
    notes: Notes,
}
impl Opened {
    fn read(library: &Library, project: &str) -> Result<Opened> {
        let contents = library.contents(project)?;
        let mut scenes: Vec<Scene> = contents.scenes.into_iter().map(Scene::new).collect();
        for scene in &mut scenes {
            scene.spare = library.has_spare(&scene.file.id);
        }
        anyhow::ensure!(!scenes.is_empty(), "There are no scenes yet.");

        let place = Places::read().places.remove(project);
        let (view, at) = place.unzip();
        let view = view_or_first(view, &contents.episodes, &scenes);
        let at = at.filter(|id| scenes.iter().any(|s| &s.file.id == id));
        Ok(Opened {
            title: library.title(project),
            notes: library.notes(project),
            film: contents.film,
            episodes: contents.episodes,
            scenes,
            view,
            at: at.map(|id| At {
                id,
                kind: Kind::Action,
                line: 0,
            }),
        })
    }
}

fn lines_of(scenes: &[Scene]) -> Vec<SceneLines<'_>> {
    scenes.iter().map(Scene::as_lines).collect()
}

impl App {
    /// Opens the script that was open last, or else the first one, in `$WREADY_DIR` or
    /// `~/Projects/wReady`.
    pub fn open() -> Result<App> {
        let root = variable("WREADY_DIR").unwrap_or_else(folder);
        let library = Library::open(root)?;
        let scripts = library.scripts();
        let last = Places::read().open;
        let project = scripts.iter().find(|(id, _)| *id == last);
        let (project, _) = project
            .or(scripts.first())
            .ok_or_else(|| anyhow::anyhow!("There are no scenes yet."))?
            .clone();
        let opened = Opened::read(&library, &project)?;
        let drafts = Drafts::read();
        let shelf = drafts.open_shelf(&project, &opened.notes);
        let marking = drafts.open_marking(&project);
        let drawer = (marking.is_some() && drafts.beside).then_some(Drawer::Beside);

        Ok(App {
            title: Signal::new(opened.title),
            notes: Signal::new(opened.notes),
            library: CopyValue::new(library),
            project: Signal::new(project),
            scripts: Signal::new(scripts),
            page: CopyValue::new(None),
            film: Signal::new(opened.film),
            episodes: Signal::new(opened.episodes),
            scenes: Signal::new(opened.scenes),
            view: Signal::new(opened.view),
            at: Signal::new(opened.at),
            notice: Signal::new(None),
            form: Signal::new(None),
            moving: Signal::new(None),
            marking: Signal::new(marking),
            drawer: Signal::new(drawer),
            tab: Signal::new(Tab::Scene),
            whose: Signal::new(None),
            shelf: Signal::new(shelf),
            search: Signal::new(None),
            texts: Signal::new(Vec::new()),
            drafts: CopyValue::new(drafts.texts),
            drafts_waiting: CopyValue::new(false),
            drafts_written: CopyValue::new(String::new()),
        })
    }

    /* ── What the window shows ── */

    pub fn rows(self) -> Vec<Row> {
        let (scenes, notes) = (self.scenes.read(), self.notes.read());
        let on = |id: &String| {
            let notes = notes.on_scenes.iter();
            notes.filter(|note| note.scene.as_ref() == Some(id)).count()
        };
        let rows = scenes.iter().map(|scene| Row {
            id: scene.file.id.clone(),
            title: scene.file.title.clone(),
            number: scene.file.number,
            episode: scene.file.episode.clone(),
            conflict: scene.conflict.is_some(),
            spare: scene.spare,
            notes: on(&scene.file.id),
        });
        rows.collect()
    }

    /// What the episode or the list in view is called: its short and its full name. A film
    /// needs none.
    pub fn view_name(self) -> Option<(String, String)> {
        let view = self.view.read();
        let both = |name: &str| Some((name.to_string(), name.to_string()));
        match view.as_str() {
            "" if *self.film.read() => None,
            "" => both("Whole series"),
            UNPLACED => both("Unplaced scenes"),
            view => {
                let episodes = self.episodes.read();
                let episode = episodes.iter().find(|episode| episode.id == view)?;
                Some((episode.name(), episode.full_name()))
            }
        }
    }

    pub fn health(self) -> (Health, String) {
        let scenes = self.scenes.read();
        if let Some(error) = scenes.iter().find_map(|scene| scene.error.clone()) {
            (Health::Problem, error)
        } else if scenes.iter().any(|scene| scene.conflict.is_some()) {
            (
                Health::Problem,
                "Not saved: see the note in the script".into(),
            )
        } else if scenes.iter().any(|scene| scene.saving || scene.waiting) {
            (Health::Busy, "Saving…".into())
        } else {
            (Health::Saved, "Saved".into())
        }
    }

    pub fn page_count(self) -> usize {
        self.with_parts(|parts| pages::lay_out(parts).len())
    }

    /// What there is to know about the place of the cursor.
    pub fn insight(self) -> Insight {
        let at = self.at.read();
        let Some(at) = at.as_ref() else {
            return Insight::default();
        };
        let (scenes, episodes) = (self.scenes.read(), self.episodes.read());
        let own = scenes.iter().find(|scene| scene.file.id == at.id);
        let own = own.map_or("", |scene| scene.file.episode.as_str());
        // Without a place it only counts for whoever is writing it
        let counts = |scene: &&Scene| {
            scene.file.id == at.id
                || has_place(&episodes, &scene.file.episode)
                || (own != UNPLACED && scene.file.episode == own)
        };
        let scenes: Vec<SceneLines> = scenes.iter().filter(counts).map(Scene::as_lines).collect();
        let placed = |episode: &str| has_place(&episodes, episode);
        insight::look(&scenes, &self.notes.read(), &at.id, at.line, placed)
    }

    /// Everything someone says, also in scenes without a place.
    pub fn voice(self, name: &str) -> Voice {
        let (scenes, at) = (self.scenes.read(), self.at.read());
        let (id, line) = at.as_ref().map_or(("", 0), |at| (at.id.as_str(), at.line));
        insight::voice(
            &lines_of(&scenes),
            &self.notes.read().people,
            name,
            id,
            line,
        )
    }

    /// Everyone who speaks or has a profile.
    pub fn everyone(self) -> Vec<String> {
        insight::everyone(&lines_of(&self.scenes.read()), &self.notes.read().people)
    }

    /// The scenes in view, ready to print.
    fn with_parts<T>(self, work: impl FnOnce(&[Part]) -> T) -> T {
        let (scenes, episodes) = (self.scenes.read(), self.episodes.read());
        let view = self.view.read();
        let mut shown = "";
        let mut parts = Vec::new();
        for scene in scenes
            .iter()
            .filter(|scene| in_view(&episodes, &view, &scene.file.episode))
        {
            let begins = view.is_empty() && scene.file.episode != shown;
            shown = &scene.file.episode;
            let episode = episodes
                .iter()
                .find(|episode| begins && episode.id == shown);
            parts.push(Part {
                episode: episode.map(Episode::full_name),
                blocks: &scene.blocks,
            });
        }
        work(&parts)
    }

    fn say(self, text: impl Into<String>) {
        let mut notice = self.notice;
        notice.set(Some(Notice {
            text: text.into(),
            undo: None,
        }));
    }

    /* ── The typing area ── */

    fn tell(self, message: serde_json::Value) {
        if let Some(page) = *self.page.read() {
            // Only fails when the window is gone
            let _ = page.send(message);
        }
    }

    /// Starts the typing area and listens to it for as long as the window is open.
    pub async fn listen(self) {
        let mut page = document::eval(include_str!("editor.js"));
        let mut own = self.page;
        own.set(Some(page));
        loop {
            match page.recv::<FromPage>().await {
                Ok(message) => self.hear(message),
                Err(dioxus::document::EvalError::Serialization(error)) => {
                    eprintln!("wready-script: a message from the page can't be read: {error}");
                }
                Err(error) => {
                    self.say(format!(
                        "The typing area stopped ({error}). Close the window and open it again."
                    ));
                    return;
                }
            }
        }
    }

    fn hear(self, message: FromPage) {
        match message {
            FromPage::Ready => self.load_all(),
            FromPage::Changed { id, lines } => {
                self.edit(&id, |scene| scene.set_lines(lines));
                self.save_soon(id, SAVE_DELAY);
            }
            FromPage::At(now) => {
                let known = |scene: &Scene| scene.file.id == now.id;
                if !self.scenes.peek().iter().any(known) {
                    return; // From the script that was open before this one
                }
                let mut at = self.at;
                let elsewhere = at.peek().as_ref().is_none_or(|before| before.id != now.id);
                at.set(Some(now));
                if elsewhere {
                    self.remember_place();
                }
            }
            FromPage::Note { id, spot } => self.open_notes(id, spot),
            FromPage::Uncover => self.close_shelf(),
            FromPage::Paste(text) => {
                let lines: Vec<Line> = blocks::parse(&text, From::Paste)
                    .blocks
                    .into_iter()
                    .map(|block| Line {
                        kind: block.kind,
                        text: block.text,
                        from: None,
                    })
                    .collect();
                self.tell(json!({ "insert": lines }));
            }
            FromPage::Save => {
                run(async move {
                    self.save_all().await;
                });
            }
            FromPage::Pdf => self.pdf(),
            FromPage::Find(words) => self.find(words),
            FromPage::Escape if self.shelf.peek().is_some() => self.shelf_back(),
            FromPage::Escape if self.only_searching() => self.close_search(),
            FromPage::Escape => {
                let (mut moving, mut form) = (self.moving, self.form);
                moving.set(None);
                form.set(None);
                if self.marking.peek().is_some() {
                    self.stop_marking();
                } else {
                    self.close_drawer();
                }
            }
            FromPage::Returned => self.returned(),
        }
    }

    /// Sends scenes to the typing area.
    fn load(self, ids: &[String]) {
        let load: Vec<_> = {
            let scenes = self.scenes.peek();
            let wanted = scenes.iter().filter(|scene| ids.contains(&scene.file.id));
            wanted
                .map(|scene| json!({ "id": scene.file.id, "lines": scene.lines() }))
                .collect()
        };
        if !load.is_empty() {
            self.tell(json!({ "load": load }));
        }
    }

    /// Sends the whole script and goes to where it was left.
    fn load_all(self) {
        let order = self.order().scenes;
        let ids: Vec<String> = order.into_iter().map(|(id, _)| id).collect();
        self.load(&ids);
        self.show_spots();
        let place = self.at.peek().clone();
        if let Some(place) = place {
            // Not with `go`: that would close the panel with a form that was left open
            self.tell(json!({ "go": { "id": place.id } }));
        }
    }

    fn remember_place(self) {
        let view = self.view.peek().clone();
        let id = self
            .at
            .peek()
            .as_ref()
            .map(|at| at.id.clone())
            .unwrap_or_default();
        let mut places = Places::read();
        places.open = self.project.peek().clone();
        places.places.insert(places.open.clone(), (view, id));
        // Losing this only means starting at the top next time
        let _ = write_own(&own_file("last-place"), &json!(places).to_string());
    }

    /* ── More than one script ── */

    /// Opens or closes the list of scripts.
    pub fn list_scripts(self) {
        let (mut drawer, mut scripts) = (self.drawer, self.scripts);
        if *drawer.peek() == Some(Drawer::Scripts) {
            return drawer.set(None);
        }
        scripts.set(self.library.read().scripts());
        drawer.set(Some(Drawer::Scripts));
    }

    pub fn open_script(self, project: String) {
        run(self.turn_to(project));
    }

    /// Saves this script and shows another one in its place.
    async fn turn_to(self, project: String) {
        self.close_drawer();
        if *self.project.peek() == project {
            return;
        }
        let (library, name) = (self.library.read().clone(), project.clone());
        let opened = match spawn_blocking(move || Opened::read(&library, &name)).await {
            Ok(Ok(opened)) => opened,
            Ok(Err(error)) => return self.say(format!("That script can't be opened: {error:#}")),
            Err(error) => return self.say(format!("That script can't be opened: {error}")),
        };
        if !self.finish().await {
            return self.say("The other script isn't open yet, because some words in this one aren't saved. Look at the message at the top right.");
        }
        self.close_search();
        // Nothing waits from here on, so no words can arrive for the script that goes away
        let App {
            project: mut own,
            mut title,
            mut film,
            mut episodes,
            mut scenes,
            mut view,
            mut at,
            mut notes,
            mut notice,
            mut form,
            mut moving,
            mut marking,
            mut shelf,
            mut whose,
            ..
        } = self;
        own.set(project);
        title.set(opened.title);
        film.set(opened.film);
        episodes.set(opened.episodes);
        scenes.set(opened.scenes);
        view.set(opened.view);
        at.set(opened.at);
        notes.set(opened.notes);
        notice.set(None);
        form.set(None);
        moving.set(None);
        marking.set(None);
        shelf.set(None);
        whose.set(None);
        self.remember_place();
        document::eval("scrollTo(0, 0)");
        self.load_all();
    }

    pub fn new_script(self, title: String, series: bool) {
        let title = title.trim().to_string();
        if title.is_empty() {
            return;
        }
        run(async move {
            let library = self.library.read().clone();
            let made = spawn_blocking(move || library.new_script(&title, series)).await;
            match made {
                Ok(Ok(project)) => {
                    self.turn_to(project.clone()).await;
                    let first = self.scenes.peek().first().map(|s| s.file.id.clone());
                    if *self.project.peek() == project {
                        self.tell(json!({ "go": { "id": first, "end": true } }));
                    }
                }
                Ok(Err(error)) => self.say(format!("The script wasn't made: {error:#}.")),
                Err(error) => self.say(format!("The script wasn't made: {error}.")),
            }
        });
    }

    /// Adds an episode after the last one, or one without a place when it has a title.
    pub fn new_episode(self, title: String) {
        run(async move {
            let title = title.trim().to_string();
            let added = self.reorganise(move |library, project, order| {
                library.new_episode(project, order, &title)
            });
            if let Some((scene, episode)) = added.await {
                self.show(episode);
                self.close_drawer();
                self.tell(json!({ "go": { "id": scene, "end": true } }));
            }
        });
    }

    pub fn rename_episode(self, id: String, title: String) {
        run(async move {
            let known = self.episodes.peek().iter().find(|ep| ep.id == id).cloned();
            let Some(mut episode) = known else {
                return;
            };
            episode.title = title.trim().to_string();
            self.reorganise(move |library, project, _| library.rename_episode(project, &episode))
                .await;
        });
    }

    /// Gives an episode another place in the series, or none. The others are numbered again.
    pub fn move_episode(self, id: String, place: EpisodePlace) {
        run(async move {
            let own = id.clone();
            let done = self.reorganise(move |library, project, order| {
                let mut next = order.clone();
                next.put_episode(&own, &place);
                library.arrange(project, &next)?;
                Ok(order)
            });
            let Some(order) = done.await else {
                return;
            };
            let episode = self.episodes.peek().iter().find(|ep| ep.id == id).cloned();
            let Some(episode) = episode else {
                return;
            };
            let name = match episode.title.as_str() {
                "" => "It".to_string(),
                title => format!("“{title}”"),
            };
            let text = match episode.number {
                Some(number) => format!("{name} is now episode {number}."),
                None => format!("{name} has no place in the series now."),
            };
            self.say_with_undo(text, order, None, None);
            self.close_drawer();
            self.show(id);
        });
    }

    /// Takes away an episode that has no scenes.
    pub fn delete_episode(self, id: String) {
        run(async move {
            let known = self.episodes.peek().iter().find(|ep| ep.id == id).cloned();
            let name = known.map(|episode| episode.full_name()).unwrap_or_default();
            let gone = id.clone();
            let done = self.reorganise(move |library, project, order| {
                let full = order.scenes.iter().any(|(_, episode)| *episode == gone);
                anyhow::ensure!(!full, "there are scenes in it");
                library.delete_episode(project, &gone)?;
                let mut left = order.clone();
                left.put_episode(&gone, &EpisodePlace::None);
                library.arrange(project, &left)?;
                Ok(order)
            });
            if let Some(order) = done.await {
                let text = format!("“{name}” is deleted.");
                self.say_with_undo(text, order, Some(Deleted::Episode(id)), None);
            }
        });
    }

    pub fn show(self, view: String) {
        let mut own = self.view;
        own.set(view);
        self.remember_place();
        document::eval("scrollTo(0, 0)");
    }

    pub fn close_drawer(self) {
        let mut drawer = self.drawer;
        if drawer.peek().is_some() {
            drawer.set(None);
        }
    }

    pub fn go(self, id: &str) {
        self.close_drawer();
        self.tell(json!({ "go": { "id": id } }));
    }

    /// Goes to a scene that may be in an episode that isn't in view.
    pub fn visit(self, id: &str) {
        self.bring_in_view(id);
        self.go(id);
    }

    /// Goes to the words that a note is about.
    pub fn visit_spot(self, id: &str, spot: &Spot) {
        self.bring_in_view(id);
        self.close_drawer();
        self.tell(json!({ "go": { "id": id, "spot": spot } }));
    }

    pub fn show_tab(self, value: Tab) {
        let mut tab = self.tab;
        tab.set(value);
        self.panel_top();
    }

    /// Chooses who the quotes and the lines are of, and goes on writing.
    pub fn choose_whose(self, name: Option<String>) {
        let mut whose = self.whose;
        whose.set(name);
        self.tell(json!({ "resume": true }));
    }

    /// Scrolls the panel up, for other text in it.
    pub fn panel_top(self) {
        document::eval("document.querySelector('.beside')?.scrollTo(0, 0)");
    }

    /// Goes to a line of a scene.
    pub fn visit_line(self, id: &str, line: usize) {
        self.bring_in_view(id);
        self.close_drawer();
        self.tell(json!({ "go": { "id": id, "line": line } }));
    }

    /* ── Search ── */

    /// Opens the search, for these words or for those of the last time it was open.
    pub fn find(self, words: Option<String>) {
        let (mut search, mut drawer, mut moving) = (self.search, self.drawer, self.moving);
        let (before, opened) = match search.peek().as_ref() {
            Some(search) => (search.words.clone(), search.opened + 1),
            None => (String::new(), 0),
        };
        moving.set(None);
        search.set(Some(Search {
            words: words.unwrap_or(before),
            replacing: false,
            new: String::new(),
            now: None,
            except: Vec::new(),
            except_groups: Vec::new(),
            busy: false,
            opened,
        }));
        drawer.set(Some(Drawer::Search));
        self.read_texts();
    }

    /// Whether nothing is open over the search.
    fn only_searching(self) -> bool {
        self.search.peek().is_some()
            && self.moving.peek().is_none()
            && self.form.peek().is_none()
            && self.marking.peek().is_none()
            && matches!(*self.drawer.peek(), None | Some(Drawer::Search))
    }

    /// Closes the search. The cursor goes to the place that was gone to last.
    pub fn close_search(self) {
        let (mut search, mut drawer, mut texts) = (self.search, self.drawer, self.texts);
        if search.peek().is_none() {
            return;
        }
        search.set(None);
        texts.set(Vec::new());
        if *drawer.peek() == Some(Drawer::Search) {
            drawer.set(None);
        }
        self.tell(json!({ "found": null }));
    }

    pub fn change_search(self, change: impl FnOnce(&mut Search)) {
        let mut search = self.search;
        if let Some(search) = search.write().as_mut() {
            change(search);
        }
    }

    /// Looks for other words.
    pub fn look_for(self, words: String) {
        let same = |search: &Search| search.words == words;
        if !self.search.peek().as_ref().is_some_and(same) {
            self.change_search(|search| {
                search.words = words;
                search.now = None;
                search.except.clear();
            });
        }
    }

    /// Every place in the scenes with the words, in the order of the script.
    pub fn hits(self) -> Vec<Hit> {
        let wanted = self.search.read().as_ref().and_then(Search::wanted);
        let Some(words) = wanted else {
            return Vec::new();
        };
        self.places_of(&words)
    }

    pub fn places_of(self, words: &Words) -> Vec<Hit> {
        let scenes = self.scenes.read();
        let hits = scenes
            .iter()
            .flat_map(|scene| search::in_scene(words, &scene.file.id, &scene.blocks));
        hits.collect()
    }

    /// Goes to the next or the previous place, and stays in the search.
    pub fn step(self, back: bool) {
        let hits = self.hits();
        let Some(last) = hits.len().checked_sub(1) else {
            return;
        };
        let now = self.search.peek().as_ref().and_then(|search| search.now);
        let now = now.filter(|now| *now <= last);
        let next = match now {
            Some(now) if back => now.checked_sub(1).unwrap_or(last),
            Some(now) => (now + 1) % (last + 1),
            // The first one from the cursor on, or the last one before it
            None => {
                let scenes = self.scenes.peek();
                let place = |id: &str| scenes.iter().position(|scene| scene.file.id == id);
                let at = self.at.peek();
                let at = at.as_ref().map(|at| (place(&at.id), at.line));
                let first = hits
                    .iter()
                    .position(|hit| Some((place(&hit.place.scene), hit.line)) >= at);
                match first {
                    Some(first) if !back => first,
                    Some(first) => first.checked_sub(1).unwrap_or(last),
                    None if back => last,
                    None => 0,
                }
            }
        };
        self.show_hit(next, &hits[next], true);
    }

    /// Goes to one of the places: with the cursor, or only to `look`.
    pub fn show_hit(self, index: usize, hit: &Hit, look: bool) {
        self.change_search(|search| search.now = Some(index));
        self.bring_in_view(&hit.place.scene);
        self.close_drawer();
        let offset = hit.span().0;
        self.tell(json!({
            "go": { "id": hit.place.scene, "line": hit.line, "offset": offset, "look": look }
        }));
    }

    /// Has the typing area colour these places.
    pub fn show_hits(self, hits: &[Hit], now: Option<usize>) {
        let found = hits.iter().enumerate().map(|(index, hit)| {
            let (start, end) = hit.span();
            let now = now == Some(index);
            json!({ "id": hit.place.scene, "line": hit.line, "start": start, "end": end, "now": now })
        });
        self.tell(json!({ "found": found.collect::<Vec<_>>() }));
    }

    /// Reads the files that the search looks in besides the scenes.
    fn read_texts(self) {
        if self.search.peek().is_none() {
            return;
        }
        let (library, project) = (self.library.read().clone(), self.project.peek().clone());
        run(async move {
            let read = spawn_blocking(move || library.everything(&project)).await;
            let mut texts = self.texts;
            if let (Ok(read), true) = (read, self.search.peek().is_some())
                && read != *texts.peek()
            {
                texts.set(read);
            }
        });
    }

    /// Puts the new words in every place that isn't left out.
    pub fn replace(self) {
        // A second click would find nothing left, and take the first one's Undo away
        let search = self.search.peek().clone().filter(|search| !search.busy);
        let Some(search) = search else {
            return;
        };
        let Some(rename) = Rename::new(&search.words, &search.new) else {
            return;
        };
        let groups = GROUPS.iter();
        let groups = groups.filter(|(name, _)| !search.except_groups.contains(name));
        let change = Everywhere {
            rename,
            except: search.except,
            kinds: groups.flat_map(|(_, kinds)| *kinds).copied().collect(),
        };
        self.change_search(|search| search.busy = true);
        run(async move {
            let done = self
                .reorganise(move |library, project, _| library.rename_everywhere(project, &change));
            let done = done.await;
            self.change_search(|search| search.busy = false);
            let Some(done) = done else {
                return;
            };
            self.change_search(|own| {
                own.words = search.new.clone();
                own.replacing = false;
                own.new.clear();
                own.now = None;
                own.except.clear();
                own.opened += 1;
            });
            let places = |count: usize| match count {
                1 => "1 place".to_string(),
                count => format!("{count} places"),
            };
            let (script, rest) = (places(done.in_script), places(done.elsewhere));
            let places = match (done.in_script, done.elsewhere) {
                (_, 0) => format!("{script} in the script"),
                (0, _) => format!("{rest} in your notes"),
                _ => format!("{script} in the script and {rest} in your notes"),
            };
            let mut notice = self.notice;
            notice.set(Some(Notice {
                text: format!(
                    "“{}” is now “{}” in {places}.",
                    search.words.trim(),
                    search.new.trim()
                ),
                undo: Some(Undo::Files(done.files)),
            }));
        });
    }

    fn bring_in_view(self, id: &str) {
        let episode = self
            .scenes
            .peek()
            .iter()
            .find(|scene| scene.file.id == id)
            .map(|scene| scene.file.episode.clone());
        let Some(episode) = episode else {
            return;
        };
        if !in_view(&self.episodes.peek(), &self.view.peek(), &episode) {
            self.show(episode);
        }
    }

    /// Tells the typing area which words have a note, to colour them.
    pub fn show_spots(self) {
        let notes = self.notes.read();
        let spots = notes.on_scenes.iter().filter_map(|note| {
            let spot = note.spot.as_ref()?;
            Some(json!({ "id": note.scene, "words": spot.words, "before": spot.before }))
        });
        let spots: Vec<_> = spots.collect();
        self.tell(json!({ "spots": spots }));
    }

    /// Whether a scene still has the words that a note is about.
    pub fn has_spot(self, id: &str, spot: &Spot) -> bool {
        let scenes = self.scenes.read();
        let scene = scenes.iter().find(|scene| scene.file.id == id);
        scene.is_some_and(|scene| spot.is_in(&scene.blocks))
    }

    /* ── Saving ── */

    fn edit<T>(self, id: &str, change: impl FnOnce(&mut Scene) -> T) -> Option<T> {
        let mut scenes = self.scenes;
        let mut scenes = scenes.write();
        scenes
            .iter_mut()
            .find(|scene| scene.file.id == id)
            .map(change)
    }

    fn save_soon(self, id: String, delay: Duration) {
        let Some(edit) = self.edit(&id, |scene| {
            scene.waiting = scene.conflict.is_none();
            scene.edits += 1;
            scene.edits
        }) else {
            return;
        };
        run(async move {
            sleep(delay).await;
            let still = |scene: &Scene| scene.file.id == id && scene.edits == edit;
            let quiet = self.scenes.peek().iter().any(still);
            if quiet {
                self.save(id).await;
            }
        });
    }

    async fn save(self, id: String) {
        let job = self.edit(&id, |scene| {
            if scene.saving || scene.conflict.is_some() {
                return None;
            }
            scene.waiting = false;
            if !scene.unsaved() {
                scene.error = None;
                return None;
            }
            scene.saving = true;
            Some((scene.file.raw.clone(), scene.body()))
        });
        let Some(Some((known, body))) = job else {
            return;
        };
        let library = self.library.read().clone();
        let file = id.clone();
        let saved = spawn_blocking(move || library.save(&file, &known, &body)).await;
        let again = self.edit(&id, |scene| {
            scene.saving = false;
            scene.error = None;
            match saved {
                Ok(Ok(Saved::Yes(raw))) => {
                    scene.file.raw = raw;
                    scene.unsaved().then_some(SAVE_DELAY)
                }
                Ok(Ok(Saved::ChangedElsewhere(raw))) => {
                    scene.waiting = false;
                    scene.conflict = Some(raw);
                    None
                }
                Ok(Err(error)) => {
                    scene.error = Some(format!("Not saved: {error}. wReady keeps trying."));
                    Some(RETRY_DELAY)
                }
                Err(error) => {
                    scene.error = Some(format!("Not saved: {error}. wReady keeps trying."));
                    Some(RETRY_DELAY)
                }
            }
        });
        if let Some(Some(delay)) = again {
            self.save_soon(id, delay);
        }
    }

    /// Saves everything now. False when something can't be saved.
    pub async fn save_all(self) -> bool {
        self.write_drafts();
        // A second round for what was typed, or was already being saved, during the first
        for _ in 0..3 {
            while self.scenes.peek().iter().any(|scene| scene.saving) {
                sleep(Duration::from_millis(10)).await;
            }
            let open: Vec<String> = self
                .scenes
                .peek()
                .iter()
                .filter(|scene| scene.waiting || scene.error.is_some() || scene.unsaved())
                .map(|scene| scene.file.id.clone())
                .collect();
            for id in open {
                self.save(id).await;
            }
        }
        !self.scenes.peek().iter().any(Scene::busy)
    }

    /// Saves everything, with the last keys that may still be on their way to the typing area
    /// and back.
    pub async fn finish(self) -> bool {
        let pause = "await new Promise((done) => setTimeout(done, 150)); return 1";
        let pause = document::eval(pause).join::<u8>();
        let _ = timeout(Duration::from_millis(1500), pause).await;
        sleep(Duration::from_millis(30)).await;
        self.save_all().await
    }

    /// Counts every change, to tell whether there is a new one.
    #[cfg(not(target_os = "android"))]
    pub fn edits(self) -> u64 {
        self.scenes.peek().iter().map(|scene| scene.edits).sum()
    }

    /// Ends a conflict with the text in the window, or with the other version.
    pub fn settle(self, id: String, keep_mine: bool) {
        let library = self.library.read().clone();
        run(async move {
            // It may have changed again since the note appeared
            let Ok(file) = library.read(&id) else {
                return self.say("The other version can't be read. Nothing was changed.");
            };
            self.edit(&id, |scene| {
                if keep_mine {
                    scene.file.raw = file.raw;
                    scene.conflict = None;
                } else {
                    // Only the whole script tells which list a scene without an episode is in
                    let episode = scene.file.episode.clone();
                    scene.take(SceneFile { episode, ..file });
                }
            });
            if keep_mine {
                self.save(id).await;
            } else {
                self.load(&[id]);
            }
        });
    }

    /// Chooses between the two versions of a scene that was changed on two devices.
    pub fn choose(self, id: String, spare: bool) {
        run(async move {
            self.reorganise(move |library, _, _| library.choose(&id, spare))
                .await;
        });
    }

    /* ── Changes to the files from elsewhere, such as the other computer ── */

    /// Looks at the files again when the window is used again after another one.
    pub fn returned(self) {
        run(self.refresh());
    }

    /// Takes over what changed in the files. Scenes with unsaved words keep them.
    async fn refresh(self) {
        let before: Vec<(String, String)> = {
            let scenes = self.scenes.peek();
            scenes
                .iter()
                .map(|scene| (scene.file.id.clone(), scene.file.raw.clone()))
                .collect()
        };
        let (library, project) = (self.library.read().clone(), self.project.peek().clone());
        let own = project.clone();
        let read = spawn_blocking(move || {
            let contents = library.contents(&project).ok()?;
            let spares = contents
                .scenes
                .iter()
                .filter(|file| library.has_spare(&file.id));
            let spares: Vec<String> = spares.map(|file| file.id.clone()).collect();
            Some((contents, spares, library.notes(&project)))
        });
        let Ok(Some((contents, spares, notes))) = read.await else {
            return; // Saving reports it when the files can't be reached
        };
        if *self.project.peek() != own {
            return; // Another script was opened in the meantime
        }
        if notes != *self.notes.peek() {
            let mut own = self.notes;
            own.set(notes);
        }
        self.read_texts();
        // The view of an episode that is gone moves on once the scenes are known
        self.take_episodes(contents.film, contents.episodes);
        let files = contents.scenes;
        let spare = |scene: &Scene| spares.contains(&scene.file.id);
        if self
            .scenes
            .peek()
            .iter()
            .any(|scene| scene.spare != spare(scene))
        {
            let mut scenes = self.scenes;
            for scene in scenes.write().iter_mut() {
                scene.spare = spare(scene);
            }
        }
        // Saved in the meantime: what was read may be older
        let fresh = |scene: &Scene| {
            before
                .iter()
                .any(|(id, raw)| *id == scene.file.id && *raw == scene.file.raw)
        };
        let differs = {
            let scenes = self.scenes.peek();
            scenes.len() != files.len() || scenes.iter().zip(&files).any(|(a, b)| a.file != *b)
        };
        if !differs {
            return self.keep_view();
        }

        let place: BTreeMap<String, usize> = files
            .iter()
            .enumerate()
            .map(|(index, file)| (file.id.clone(), index))
            .collect();
        let mut load = Vec::new();
        {
            let mut scenes = self.scenes;
            let mut scenes = scenes.write();
            scenes.retain(|scene| {
                scene.busy() || !fresh(scene) || files.iter().any(|file| file.id == scene.file.id)
            });
            for file in files {
                match scenes.iter_mut().find(|scene| scene.file.id == file.id) {
                    None => {
                        load.push(file.id.clone());
                        scenes.push(Scene::new(file));
                    }
                    Some(scene) if !fresh(scene) || scene.file == file => {}
                    Some(scene) => {
                        let text = |raw: &str| blocks::split_file(raw).1.to_string();
                        if text(&file.raw) == text(&scene.file.raw) {
                            scene.file = file;
                        } else if scene.busy() {
                            // Saving it will show the conflict
                            scene.file = SceneFile {
                                raw: scene.file.raw.clone(),
                                ..file
                            };
                        } else {
                            load.push(file.id.clone());
                            scene.take(file);
                        }
                    }
                }
            }
            // One with unsaved words whose file is gone comes last
            scenes.sort_by_key(|scene| place.get(&scene.file.id).copied().unwrap_or(usize::MAX));
        }
        self.keep_view();
        self.load(&load);
    }

    fn take_episodes(self, film: bool, episodes: Vec<Episode>) {
        let (mut own_film, mut own) = (self.film, self.episodes);
        if *own_film.peek() != film {
            own_film.set(film);
        }
        if *own.peek() != episodes {
            own.set(episodes);
        }
    }

    /// Goes to the start when what was in view is gone.
    fn keep_view(self) {
        let view = self.view.peek().clone();
        let next = view_or_first(
            Some(view.clone()),
            &self.episodes.peek(),
            &self.scenes.peek(),
        );
        if next != view {
            self.show(next);
        }
    }

    /* ── Adding, moving, naming and deleting scenes ── */

    fn order(self) -> Order {
        let (scenes, episodes) = (self.scenes.peek(), self.episodes.peek());
        let placed = episodes.iter().filter(|episode| episode.number.is_some());
        Order {
            episodes: placed.map(|episode| episode.id.clone()).collect(),
            scenes: scenes
                .iter()
                .map(|s| (s.file.id.clone(), s.file.episode.clone()))
                .collect(),
        }
    }

    fn say_with_undo(
        self,
        text: String,
        order: Order,
        restore: Option<Deleted>,
        earlier: Option<Box<Notice>>,
    ) {
        let mut notice = self.notice;
        let episodes = self.episodes.peek();
        notice.set(Some(Notice {
            text,
            undo: Some(Undo::Scenes(EarlierOrder {
                order,
                known: episodes.iter().map(|ep| ep.id.clone()).collect(),
                restore,
                earlier,
            })),
        }));
    }

    /// Changes the scene files with everything saved and up to date, and shows the result.
    async fn reorganise<T: Send + 'static>(
        self,
        work: impl FnOnce(&Library, &str, Order) -> Result<T> + Send + 'static,
    ) -> Option<T> {
        let (mut form, mut moving, mut notice) = (self.form, self.moving, self.notice);
        form.set(None);
        moving.set(None);
        notice.set(None);
        if !self.save_all().await {
            self.say("Nothing was changed, because some words aren't saved yet. Look at the message at the top right.");
            return None;
        }
        self.refresh().await;
        let (library, project, order) = (
            self.library.read().clone(),
            self.project.peek().clone(),
            self.order(),
        );
        let done = spawn_blocking(move || work(&library, &project, order)).await;
        self.refresh().await;
        match done {
            Ok(Ok(done)) => Some(done),
            Ok(Err(error)) => {
                self.say(format!("That didn't work: {error:#}."));
                None
            }
            Err(error) => {
                self.say(format!("That didn't work: {error}."));
                None
            }
        }
    }

    /// Adds a scene after another one, or else to the ones without a place.
    pub fn add_scene(self, after: Option<String>, title: String, heading: String) {
        run(async move {
            let title = if title.trim().is_empty() {
                NEW_SCENE.into()
            } else {
                title.trim().to_string()
            };
            let heading = match heading.trim() {
                "" => "INT.".to_string(),
                heading => heading.to_string(),
            };
            let added = self.reorganise(move |library, project, order| {
                let (episode, before) = match after {
                    None => (UNPLACED.to_string(), None),
                    Some(after) => {
                        let known = order.scenes.iter().find(|(id, _)| *id == after);
                        let known =
                            known.ok_or_else(|| anyhow::anyhow!("the scene before it is gone"))?;
                        (known.1.clone(), order.next(&after))
                    }
                };
                let before = before.as_deref();
                library.add_scene(project, order, &episode, before, &title, &heading)
            });
            if let Some(id) = added.await {
                self.visit(&id);
                self.tell(json!({ "go": { "id": id, "end": true } }));
            }
        });
    }

    /// Adds a scene to an episode that has none.
    pub fn add_first(self, episode: String) {
        run(async move {
            let added = self.reorganise(move |library, project, order| {
                library.add_scene(project, order, &episode, None, NEW_SCENE, "INT.")
            });
            if let Some(id) = added.await {
                self.tell(json!({ "go": { "id": id, "end": true } }));
            }
        });
    }

    pub fn rename(self, id: String, title: String) {
        let title = title.trim().to_string();
        if title.is_empty() {
            return;
        }
        run(async move {
            self.reorganise(move |library, _, _| library.rename(&id, &title))
                .await;
        });
    }

    /// Puts a scene before another one, or at the end of an episode or of the unplaced ones.
    pub fn move_to(self, id: String, episode: String, before: Option<String>) {
        run(async move {
            let (scene, to) = (id.clone(), episode.clone());
            let done = self.reorganise(move |library, project, order| {
                let mut next = order.clone();
                next.put(&scene, &to, before.as_deref());
                library.arrange(project, &next)?;
                Ok(order)
            });
            let Some(order) = done.await else {
                return;
            };
            let rows = self.rows();
            let Some(row) = rows.iter().find(|row| row.id == id) else {
                return;
            };
            let title = &row.title;
            let episodes = self.episodes.peek().clone();
            let to = episodes.iter().find(|other| other.id == episode);
            let text = match to {
                None if episode == UNPLACED => format!("“{title}” has no place in the script now."),
                None => format!("“{title}” is now scene {}.", row.number),
                Some(to) if to.number.is_some() => {
                    format!("“{title}” is now scene {}, in {}.", row.number, to.name())
                }
                Some(to) => format!("“{title}” is now in “{}”.", to.name()),
            };
            self.say_with_undo(text, order, None, None);
            self.visit(&id);
        });
    }

    pub fn delete(self, id: String) {
        if self.scenes.peek().len() < 2 {
            return self.say("This is the only scene, so it stays.");
        }
        let is_delete = |notice: &Notice| matches!(&notice.undo, Some(Undo::Scenes(undo)) if undo.restore.is_some());
        let earlier = self.notice.peek().clone().filter(is_delete).map(Box::new);
        run(async move {
            let title = self
                .rows()
                .into_iter()
                .find(|row| row.id == id)
                .map(|row| row.title);
            let gone = id.clone();
            let done = self.reorganise(move |library, project, order| {
                let beats = library.beats_of(&gone);
                library.delete(&gone)?;
                let mut left = order.clone();
                left.scenes.retain(|(id, _)| *id != gone);
                library.arrange(project, &left)?;
                Ok((order, beats))
            });
            let Some((order, beats)) = done.await else {
                return;
            };
            let beats = match beats {
                0 => String::new(),
                1 => " One beat still belongs to it.".to_string(),
                beats => format!(" {beats} beats still belong to it."),
            };
            let topic = Topic::Scene { scene: id.clone() };
            let notes = match self.notes.peek().written_down(&topic).count() {
                0 => "",
                1 => " Undo also brings back the note on it.",
                _ => " Undo also brings back the notes on it.",
            };
            let text = format!("“{}” is deleted.{beats}{notes}", title.unwrap_or_default());
            if self
                .shelf
                .peek()
                .as_ref()
                .is_some_and(|shelf| shelf.topic == topic)
            {
                self.close_shelf();
            }
            self.say_with_undo(text, order, Some(Deleted::Scene(id)), earlier);
        });
    }

    pub fn undo(self, undo: Undo) {
        match undo {
            Undo::Scenes(undo) => self.undo_order(undo),
            Undo::Files(files) => run(async move {
                let mut notice = self.notice;
                notice.set(None);
                if files.iter().any(|file| file.kind == "scenes") {
                    self.reorganise(move |library, _, _| library.put_back(&files))
                        .await;
                } else {
                    self.change_notes(move |library, _| library.put_back(&files))
                        .await;
                }
            }),
        }
    }

    fn undo_order(self, undo: EarlierOrder) {
        run(async move {
            let (restore, earlier) = (undo.restore.clone(), undo.earlier.clone());
            let done = self.reorganise(move |library, project, now| {
                match &undo.restore {
                    Some(Deleted::Scene(id)) => library.restore(id)?,
                    Some(Deleted::Episode(id)) => library.restore_episode(project, id)?,
                    None => {}
                }
                let mut order = undo.order;
                // What is gone since, and what appeared, such as from the other computer
                order.scenes.retain(|(id, _)| {
                    now.scenes.iter().any(|(other, _)| other == id)
                        || matches!(&undo.restore, Some(Deleted::Scene(back)) if back == id)
                });
                for (id, episode) in &now.scenes {
                    if !order.scenes.iter().any(|(other, _)| other == id) {
                        order.put(id, episode, None);
                    }
                }
                for id in now.episodes.iter().filter(|id| !undo.known.contains(id)) {
                    order.put_episode(id, &EpisodePlace::Last);
                }
                library.arrange(project, &order)
            });
            if done.await.is_none() {
                return;
            }
            match restore {
                Some(Deleted::Scene(id)) => self.visit(&id),
                Some(Deleted::Episode(id)) => self.show(id),
                None => {}
            }
            let mut notice = self.notice;
            notice.set(earlier.map(|earlier| *earlier));
        });
    }

    /* ── Threads ── */

    /// Changes the files of threads and profiles and shows the result.
    async fn change_notes<T: Send + 'static>(
        self,
        work: impl FnOnce(&Library, &str) -> Result<T> + Send + 'static,
    ) -> Option<T> {
        let (library, project) = (self.library.read().clone(), self.project.peek().clone());
        let own = project.clone();
        let done = spawn_blocking(move || {
            let done = work(&library, &project);
            (done, library.notes(&project))
        });
        let error = match done.await {
            Ok((done, now)) => {
                if *self.project.peek() == own {
                    let mut notes = self.notes;
                    notes.set(now);
                    self.read_texts();
                }
                match done {
                    Ok(done) => return Some(done),
                    Err(error) => format!("{error:#}"),
                }
            }
            Err(error) => error.to_string(),
        };
        self.say(format!("That wasn't changed: {error}."));
        None
    }

    /// Says what a scene does to a thread, in place of what it did before, if anything.
    /// `form` is the start of the names of its drafts.
    pub fn mark(self, mark: Mark, was: Option<Moment>, now: Moment, form: String) {
        run(async move {
            let done = self.change_notes(move |library, project| match (mark, was) {
                (Mark::New(title, character), _) => {
                    library.new_thread(project, &title, character.as_deref(), now)
                }
                (Mark::Known(id), Some(was)) => {
                    library.mark(&id, &Change::Replace(was, now)).map(|_| ())
                }
                (Mark::Known(id), None) => library.mark(&id, &Change::Add(now)).map(|_| ()),
            });
            if done.await.is_some() {
                self.drop_drafts(&form);
                self.stop_marking();
            }
        });
    }

    pub fn remove_mark(self, id: String, title: String, was: Moment, form: String) {
        run(async move {
            let thread = id.clone();
            let done = self
                .change_notes(move |library, _| library.mark(&thread, &Change::Remove(was)))
                .await;
            let Some((back, known)) = done else {
                return;
            };
            self.drop_drafts(&form);
            self.stop_marking();
            let mut notice = self.notice;
            notice.set(Some(Notice {
                text: format!("Removed from “{title}”."),
                undo: Some(Undo::Files(vec![Written {
                    kind: "threads",
                    id,
                    back: Some(back),
                    known: Some(known),
                }])),
            }));
        });
    }

    /// Closes the form and puts the cursor back in the script.
    pub fn stop_marking(self) {
        let mut marking = self.marking;
        if marking.peek().is_some() {
            marking.set(None);
            self.tell(json!({ "resume": true }));
        }
    }

    /* ── Characters, locations, ideas and notes ── */

    /// Opens the shelf with the characters or the ideas in it, or closes it if they are.
    pub fn list(self, topic: Topic) {
        let now = self.shelf.peek().as_ref().map(|shelf| shelf.topic.clone());
        // The locations are opened with the same button as the characters
        if now.is_some_and(|now| discriminant(&now) == discriminant(&topic)) {
            self.close_shelf();
        } else {
            self.show_topic(topic);
        }
    }

    /// Opens the notes on a scene, with a box for a new one: on these words, or on all of it.
    pub fn open_notes(self, scene: String, spot: Option<Spot>) {
        let known = |known: &Scene| known.file.id == scene;
        if !self.scenes.peek().iter().any(known) {
            return;
        }
        let topic = Topic::Scene { scene };
        let form = topic.new_form(&self.project.peek());
        // A note that was started keeps its words, unless it is about others now
        let started = self.draft(&format!("{form}text")).is_some();
        let kept = kept_spot(&self.drafts.peek(), &form).filter(|_| started);
        self.close_drawer();
        self.show_topic(topic);
        self.set_spot(&form, spot.or(kept));
    }

    /// Says which words the new note is about, or that it is about the whole scene.
    pub fn set_spot(self, form: &str, spot: Option<Spot>) {
        let text = spot.as_ref().map(|spot| json!(spot).to_string());
        self.keep_draft(&format!("{form}spot"), text.unwrap_or_default(), "");
        self.on_shelf(|shelf| shelf.spot = spot);
    }

    pub fn show_topic(self, topic: Topic) {
        self.shelf_top();
        let mut shelf = self.shelf;
        shelf.set(Some(Shelf {
            topic,
            spot: None,
            open: None,
            adding: None,
            done: None,
        }));
    }

    /// Opens a character's profile, or the form for a new one if there is no file yet.
    pub fn open_character(self, name: &str, file: Option<String>) {
        self.show_topic(Topic::Profiles(Sort::Character));
        match file {
            Some(id) => self.open_profile(Some(id)),
            None => self.add(Some(Adding::Profile(profiles::as_name(name)))),
        }
    }

    /// Scrolls the shelf up, for another page of it.
    fn shelf_top(self) {
        document::eval("document.querySelector('.shelf')?.scrollTo(0, 0)");
    }

    /// Opens a profile, an idea or a note, or goes back to the list.
    pub fn open_profile(self, id: Option<String>) {
        self.shelf_top();
        self.on_shelf(|shelf| {
            shelf.open = id;
            shelf.adding = None;
            shelf.done = None;
        });
    }

    /// Opens a form in the shelf, or closes the one that is open.
    pub fn add(self, adding: Option<Adding>) {
        self.on_shelf(|shelf| {
            shelf.adding = adding;
            shelf.done = None;
        });
    }

    /// Closes the form, the profile or the shelf, whichever is on top.
    pub fn shelf_back(self) {
        let now = self.shelf.peek().clone();
        match now {
            Some(Shelf {
                adding: Some(_), ..
            }) => self.add(None),
            Some(Shelf { open: Some(_), .. }) => self.open_profile(None),
            Some(_) => self.close_shelf(),
            None => {}
        }
    }

    pub fn close_shelf(self) {
        let mut shelf = self.shelf;
        shelf.set(None);
        self.tell(json!({ "resume": true }));
    }

    fn on_shelf(self, change: impl FnOnce(&mut Shelf)) {
        let mut shelf = self.shelf;
        if let Some(shelf) = shelf.write().as_mut() {
            change(shelf);
        }
    }

    /* ── Words that aren't added yet ── */

    /// What was typed in a box before the form was closed without adding it.
    pub fn draft(self, key: &str) -> Option<String> {
        self.drafts.peek().get(key).cloned()
    }
    /// Whether something was typed in a form.
    pub fn has_draft(self, form: &str) -> bool {
        self.drafts.peek().keys().any(|key| key.starts_with(form))
    }
    /// Keeps what was typed in a box. `known` is what is in it without typing.
    pub fn keep_draft(self, key: &str, text: String, known: &str) {
        let mut drafts = self.drafts;
        if text == known {
            drafts.write().remove(key);
            self.write_drafts_soon();
        } else {
            self.keep(key, text);
        }
    }
    pub fn keep(self, key: &str, text: String) {
        let mut drafts = self.drafts;
        drafts.write().insert(key.to_string(), text);
        self.write_drafts_soon();
    }
    fn write_drafts_soon(self) {
        let mut waiting = self.drafts_waiting;
        if !waiting.replace(true) {
            run(async move {
                sleep(DRAFT_DELAY).await;
                waiting.set(false);
                self.write_drafts();
            });
        }
    }
    /// Forgets what was typed in the boxes of a form.
    pub fn drop_drafts(self, form: &str) {
        let mut drafts = self.drafts;
        drafts.write().retain(|key, _| !key.starts_with(form));
        self.write_drafts();
    }

    /// Notes which form is open, each time another one opens or closes.
    pub fn remember_forms(self) {
        let _ = (self.shelf.read(), self.marking.read(), self.drawer.read());
        self.write_drafts();
    }

    fn write_drafts(self) {
        let project = self.project.peek().clone();
        let shelf = self.shelf.peek().clone();
        let shelf = shelf.and_then(|shelf| {
            let profiles = matches!(shelf.topic, Topic::Profiles(_));
            let box_in_list = !profiles && shelf.open.is_none();
            let adding = shelf.adding.or(box_in_list.then_some(Adding::Idea))?;
            Some((shelf.topic, shelf.open, adding))
        });
        let marking = self.marking.peek().clone();
        let drafts = Drafts {
            texts: self.drafts.peek().clone(),
            shelf: shelf.map(|(topic, id, adding)| (project.clone(), topic, id, adding)),
            marking: marking.map(|marking| (project, marking)),
            beside: *self.drawer.peek() == Some(Drawer::Beside),
        };
        let text = json!(drafts).to_string();
        let mut written = self.drafts_written;
        // The words stay in the form when this fails, and the next change tries again
        if *written.peek() != text && write_own(&own_file("drafts"), &text).is_ok() {
            written.set(text);
        }
    }

    /* ── Changes to a profile ── */

    /// Writes something in a profile. `form` is the start of the names of its drafts.
    pub fn add_to_profile(self, profile: &Profile, change: Addition, form: String) {
        let (sort, id) = (profile.sort, profile.id.clone());
        let section = profiles::section_of(&change, profile);
        let text = match (&change, &section) {
            (Addition::Section { .. } | Addition::Detail { .. }, _) | (_, None) => "Saved.".into(),
            (_, Some(section)) => format!("Added to {section}."),
        };
        run(async move {
            let own = id.clone();
            let done = self
                .change_notes(move |library, _| library.edit_profile(sort, &own, &change))
                .await;
            // What was typed stays in the form when it couldn't be written
            let Some((back, known)) = done else {
                return;
            };
            self.drop_drafts(&form);
            self.on_shelf(|shelf| {
                if shelf.open.as_ref() != Some(&id) {
                    return;
                }
                shelf.adding = None;
                shelf.done = (back != known).then_some(Done {
                    text,
                    section,
                    undo: Undo::Files(vec![Written {
                        kind: sort.folder(),
                        id,
                        back: Some(back),
                        known: Some(known),
                    }]),
                });
            });
        });
    }

    pub fn new_profile(self, sort: Sort, name: String, group: String, form: String) {
        run(async move {
            let done = self.change_notes(move |library, project| {
                library.new_profile(project, sort, &name, &group)
            });
            let Some((id, known)) = done.await else {
                return;
            };
            self.drop_drafts(&form);
            self.on_shelf(|shelf| {
                shelf.open = Some(id.clone());
                shelf.adding = None;
                shelf.done = Some(Done {
                    text: "Made.".into(),
                    section: None,
                    undo: Undo::Files(vec![Written {
                        kind: sort.folder(),
                        id,
                        back: None,
                        known: Some(known),
                    }]),
                });
            });
        });
    }

    /* ── Changes to an idea or a note ── */

    /// Writes an idea down, or a note on a scene. `written` runs once it is in its file, to
    /// empty the box.
    pub fn new_idea(
        self,
        scene: Option<String>,
        spot: Option<Spot>,
        text: String,
        form: String,
        written: impl FnOnce() + 'static,
    ) {
        run(async move {
            let done = self.change_notes(move |library, project| match scene {
                Some(scene) => library.new_note(&scene, spot.as_ref(), &text).map(|_| ()),
                None => library.new_idea(project, &text),
            });
            if done.await.is_some() {
                self.drop_drafts(&form);
                self.on_shelf(|shelf| {
                    shelf.done = None;
                    shelf.spot = None;
                });
                written();
            }
        });
    }

    pub fn edit_idea(self, idea: Idea, text: String, form: String) {
        run(async move {
            let done = self.change_notes(move |library, _| library.edit_idea(&idea, &text));
            if done.await.is_some() {
                self.drop_drafts(&form);
                self.add(None);
            }
        });
    }

    pub fn delete_idea(self, idea: Idea) {
        run(async move {
            let own = idea.clone();
            let done = self.change_notes(move |library, _| library.delete_idea(&own));
            if let Some(gone) = done.await {
                self.idea_left(&idea, "Deleted.".into(), vec![gone]);
            }
        });
    }

    /// Moves an idea to where it belongs. `said` tells where that is.
    pub fn move_idea(self, idea: Idea, target: Target, said: String) {
        run(async move {
            let left = idea.clone();
            let done = if matches!(target, Target::Scene(Named::New(_))) {
                let work = move |library: &Library, project: &str, order| {
                    library.move_idea(project, &idea, target, order)
                };
                self.reorganise(work).await
            } else {
                let work = move |library: &Library, project: &str| {
                    library.move_idea(project, &idea, target, Order::default())
                };
                self.change_notes(work).await
            };
            if let Some(files) = done {
                self.idea_left(&left, said, files);
            }
        });
    }

    /// Goes back to the list after an idea or a note has gone from it.
    fn idea_left(self, idea: &Idea, text: String, files: Vec<Written>) {
        let topic = Topic::of(idea);
        self.drop_drafts(&forms_of(&topic, &idea.id));
        self.on_shelf(|shelf| {
            if shelf.topic == topic && shelf.open.as_ref() == Some(&idea.id) {
                shelf.open = None;
                shelf.adding = None;
                shelf.done = Some(Done {
                    text,
                    section: None,
                    undo: Undo::Files(files),
                });
            }
        });
        self.shelf_top();
    }

    /// Takes back what was just done in the shelf.
    pub fn undo_done(self, undo: Undo) {
        self.on_shelf(|shelf| shelf.done = None);
        self.undo(undo);
    }

    /// Chooses between the two versions of a profile that was changed on two devices.
    pub fn choose_profile(self, sort: Sort, id: String, spare: bool) {
        run(async move {
            self.change_notes(move |library, _| library.choose_profile(sort, &id, spare))
                .await;
        });
    }

    /* ── PDF ── */

    /// Saves what is in view as a PDF in Downloads and opens it.
    pub fn pdf(self) {
        self.print(Vec::new(), false);
    }

    /// Everyone who speaks in what is in view.
    pub fn parts(self) -> Parts {
        self.with_parts(|parts| {
            let blocks = parts.iter().flat_map(|part| part.blocks);
            let cues = blocks.filter(|block| block.kind == Kind::Character);
            Parts::of(
                &self.notes.read().people,
                cues.map(|block| block.text.as_str()),
            )
        })
    }

    /// Saves a copy for one actor, who reads everyone in `readers`.
    pub fn copy_for(self, readers: Vec<String>) {
        self.close_drawer();
        self.print(vec![readers], false);
    }

    /// Saves a copy for each character, in a folder of their own.
    pub fn copy_for_each(self) {
        self.close_drawer();
        let all = self.parts().lines.into_iter();
        self.print(all.map(|(name, _)| vec![name]).collect(), true);
    }

    /// Saves what is in view, or a copy of it for each of these readers with their lines
    /// highlighted, and opens it or the folder.
    fn print(self, copies: Vec<Vec<String>>, in_folder: bool) {
        let title = self.title.read().clone();
        let (short, subtitle) = self.view_name().unwrap_or_default();
        let name = if short.is_empty() {
            title.clone()
        } else {
            format!("{title} - {short}")
        };
        let name = name.replace('/', "-");
        let cast = self.parts();
        let scenes: Vec<(Option<String>, Vec<Block>)> = self.with_parts(|parts| {
            let parts = parts.iter();
            parts
                .map(|part| (part.episode.clone(), part.blocks.to_vec()))
                .collect()
        });
        if in_folder {
            self.say(format!("Making {} copies…", copies.len()));
        }
        run(async move {
            let made = spawn_blocking(move || -> Result<PathBuf> {
                let parts: Vec<Part> = scenes
                    .iter()
                    .map(|(episode, blocks)| Part {
                        episode: episode.clone(),
                        blocks,
                    })
                    .collect();
                let mut folder = downloads();
                if in_folder {
                    folder = free_name(&folder, &format!("{name} - table read"), "");
                }
                std::fs::create_dir_all(&folder)?;
                if copies.is_empty() {
                    let path = free_name(&folder, &name, ".pdf");
                    let bytes = pages::pdf(&title, &subtitle, "", &pages::lay_out(&parts))?;
                    std::fs::write(&path, bytes)?;
                    return Ok(path);
                }
                let mut last = PathBuf::new();
                for readers in copies {
                    let names = readers.join(", ");
                    let pages = pages::lay_out_for(&parts, |cue| cast.is_read_by(cue, &readers));
                    let bytes = pages::pdf(&title, &subtitle, &names, &pages)?;
                    // A file name can't be endless
                    let short: String = names.replace('/', "-").chars().take(60).collect();
                    last = free_name(&folder, &format!("{name} - {short}"), ".pdf");
                    std::fs::write(&last, bytes)?;
                }
                Ok(if in_folder { folder } else { last })
            });
            match made.await {
                Ok(Ok(path)) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.say(if in_folder {
                        format!("The copies are in Downloads, in the folder “{name}”.")
                    } else {
                        format!("Saved in Downloads as “{name}”.")
                    });
                    #[cfg(not(target_os = "android"))]
                    if let Ok(mut opened) =
                        std::process::Command::new("xdg-open").arg(&path).spawn()
                    {
                        // Waiting for it keeps it from staying behind as a finished process
                        spawn_blocking(move || opened.wait());
                    }
                }
                Ok(Err(error)) => self.say(format!("The PDF wasn't made: {error:#}.")),
                Err(error) => self.say(format!("The PDF wasn't made: {error}.")),
            }
        });
    }
}

/// A name that isn't taken: `Script.pdf`, then `Script (2).pdf`.
fn free_name(folder: &Path, name: &str, end: &str) -> PathBuf {
    let first = folder.join(format!("{name}{end}"));
    if !first.exists() {
        return first;
    }
    let mut numbered = (2..).map(|number| folder.join(format!("{name} ({number}){end}")));
    numbered.find(|path| !path.exists()).unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_that_an_earlier_version_left_open_still_opens() {
        let read = |shelf: &str| {
            let text = format!(r#"{{ "texts": {{ "a": "b" }}, "shelf": {shelf} }}"#);
            let drafts: Drafts = serde_json::from_str(&text).unwrap();
            drafts.shelf.map(|(_, topic, ..)| topic)
        };
        let ideas = read(r#"["show", null, null, "Idea"]"#);
        assert_eq!(ideas, Some(Topic::Ideas));
        let person = read(r#"["show", "Character", "show/bob", "Quote"]"#);
        assert_eq!(person, Some(Topic::Profiles(Sort::Character)));
        let scene = "show/s1-shed".to_string();
        let topic = Topic::Scene { scene };
        let own = json!(["show", topic, null, "Idea"]).to_string();
        assert_eq!(read(&own), Some(topic));
        assert_eq!(read("null"), None);
    }
}
