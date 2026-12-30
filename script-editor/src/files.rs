//! Reads and changes the files of the scripts on disk.
//!
//! Everything of a script is in its own folder, `src/content/scripts/<script>/`: `about.mdx`,
//! and a folder for each kind of file, such as `scenes` and `threads`. An id leaves the kind
//! out: the scene `show/episode-1/s1-shed` is `show/scenes/episode-1/s1-shed.mdx`.
//!
//! A scene's file name is only a name: other files point to it, so it never changes. The
//! order of the script is in each file's `sceneNumber`, and its place in the series in
//! `episode`.

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context, Result};

use crate::blocks::{field, heading_facts, quoted, set_field, split_file, sync_heading};
use crate::insight::{Moment, Notes, Person};
use crate::profiles::{self, Profile, Sort};
use crate::threads::{self, Change};

#[derive(Debug, Clone, PartialEq)]
pub struct SceneFile {
    /// `project/episode-1/s1-name`: its path without the ending.
    pub id: String,
    pub title: String,
    pub number: u32,
    /// `episode-1`, or nothing in a film.
    pub episode: String,
    pub raw: String,
}

/// The order of a script: each scene's id with its episode, which is empty in a film.
pub type Order = Vec<(String, String)>;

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
        ["mdx", "md"]
            .iter()
            .find_map(|end| {
                let path = self.scripts_folder().join(project);
                let raw = fs::read_to_string(path.join(format!("about.{end}"))).ok()?;
                field(split_file(&raw).0, "title")
            })
            .unwrap_or_else(|| project.to_string())
    }

    /// Every scene of a project, in script order.
    pub fn list(&self, project: &str) -> Result<Vec<SceneFile>> {
        let mut scenes = Vec::new();
        self.collect(project, &mut scenes)?;
        scenes.sort_by(|a, b| (a.number, &a.id).cmp(&(b.number, &b.id)));
        Ok(scenes)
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
            number: text("sceneNumber").parse().unwrap_or(0),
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

    /// Numbers the scenes 1, 2, 3… in this order and puts each in its episode. Only files
    /// where that changes something are written.
    pub fn arrange(&self, project: &str, order: &Order) -> Result<()> {
        for (number, (id, episode)) in (1u32..).zip(order) {
            let _lock = self.lock();
            let scene = self.read(id)?;
            let (front, body) = split_file(&scene.raw);
            let mut front = front.to_string();
            if scene.number != number {
                front = set_field(&front, "sceneNumber", &number.to_string());
            }
            if &scene.episode != episode {
                front = set_field(&front, "episode", &quoted(&format!("{project}/{episode}")));
            }
            self.change(id, &scene.raw, &(front + body))?;
        }
        Ok(())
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
            self.new_episode(&project, &Order::new())?;
        } else {
            self.create(&project, "", 1, NEW_SCENE, "INT.")?;
        }
        Ok(project)
    }

    /// Adds an episode with one empty scene after the last one. Returns the scene's id and
    /// the episode.
    pub fn new_episode(&self, project: &str, order: &Order) -> Result<(String, String)> {
        let numbers = order
            .iter()
            .filter_map(|(_, episode)| episode.strip_prefix("episode-")?.parse::<u32>().ok());
        let number = numbers.max().unwrap_or(0) + 1;
        let episode = format!("episode-{number}");
        let file = self.place("episodes", &format!("{project}/{episode}.mdx"));
        fs::create_dir_all(file.parent().unwrap_or(&self.0))?;
        match fs::File::create_new(file) {
            Ok(mut file) => file.write_all(
                format!(
                    "---\ntitle: \"Episode {number}\"\nproject: {}\nepisodeNumber: {number}\n---\n",
                    quoted(project)
                )
                .as_bytes(),
            )?,
            // Its scenes were deleted earlier
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let scene = self.create(project, &episode, order.len() as u32 + 1, NEW_SCENE, "INT.")?;
        Ok((scene, episode))
    }

    /// Creates a scene's file and returns its id. A film's scenes are in no episode.
    pub fn create(
        &self,
        project: &str,
        episode: &str,
        number: u32,
        title: &str,
        heading: &str,
    ) -> Result<String> {
        let heading = heading.to_uppercase();
        let (place, time) = heading_facts(&heading);
        let episode_line = (!episode.is_empty())
            .then(|| format!("episode: {}", quoted(&format!("{project}/{episode}"))));
        let lines = [
            "---".to_string(),
            format!("project: {}", quoted(project)),
            format!("title: {}", quoted(title)),
            format!("heading: {}", quoted(&heading)),
            format!("sceneNumber: {number}"),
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
        let name = format!("s{number}-{}", slug(title));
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

    /// The characters and the threads of a project.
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

    /// Puts the file of a thread or a profile back, unless it was changed again since. One
    /// that wasn't there before goes to `.backups/deleted/`.
    pub fn put_back(&self, kind: &str, id: &str, known: &str, back: Option<&str>) -> Result<()> {
        let _lock = self.lock();
        let (name, current) = self.text_of(kind, id)?;
        anyhow::ensure!(current == known, "it was changed again since");
        if let Some(back) = back {
            return self.write_text(kind, &name, &current, back);
        }
        let kept = self.0.join(".backups/deleted").join(inside(kind, &name));
        fs::create_dir_all(kept.parent().unwrap_or(&self.0))?;
        Ok(fs::rename(self.place(kind, &name), kept)?)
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
        let _lock = self.lock();
        let raw = threads::create(project, title, character);
        let raw = threads::edit(&raw, &Change::Add(moment))?;
        let folder = self.place("threads", project);
        fs::create_dir_all(&folder)?;
        let path = folder.join(format!("{}.md", slug(title)));
        let mut file = match fs::File::create_new(path) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                anyhow::bail!("there is a thread with this name already")
            }
            file => file?,
        };
        Ok(file.write_all(raw.as_bytes())?)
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

        let order: Order = vec![(
            "roof-dust/episode-1/s1-new-scene".into(),
            "episode-1".into(),
        )];
        let (scene, episode) = library.new_episode("roof-dust", &order).unwrap();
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
        let order: Order = [("1/s2-barn", "1"), ("1/s1-shed", "1"), ("2/s3-field", "2")]
            .map(|(id, ep)| (format!("show/episode-{id}"), format!("episode-{ep}")))
            .to_vec();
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
                .put_back("threads", "show/doubt-fear", &before, Some(&after))
                .is_err()
        );
        library
            .put_back("threads", "show/doubt-fear", &after, Some(&before))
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
                .put_back("characters", &id, &back, Some(&known))
                .is_err()
        );
        library
            .put_back("characters", &id, &known, Some(&back))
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

        library.put_back("characters", &id, &now, None).unwrap();
        assert!(!path.exists());
        assert!(
            root.0
                .join(".backups/deleted/show/characters/vince-lou.md")
                .exists()
        );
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
        let id = library
            .create("show", "episode-1", 2, "Paul's “Idea”", "ext. farm - night")
            .unwrap();
        assert_eq!(id, "show/episode-1/s2-pauls-idea");
        let order = [
            ("show/episode-1/s1-shed", "episode-1"),
            (id.as_str(), "episode-1"),
            ("show/episode-1/s2-barn", "episode-1"),
            ("show/episode-2/s3-field", "episode-2"),
        ];
        let order: Order = order
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        library.arrange("show", &order).unwrap();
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
        let again = library
            .create("show", "episode-1", 2, "Paul's idea", "")
            .unwrap();
        assert_eq!(again, "show/episode-1/s2-pauls-idea-2");
    }

    #[test]
    fn a_scene_moves_to_another_episode_without_a_new_file_name() {
        let (_root, library) = sample("move");
        let order = [("1/s2-barn", "1"), ("2/s3-field", "2"), ("1/s1-shed", "2")];
        let order: Order = order
            .iter()
            .map(|(id, ep)| (format!("show/episode-{id}"), format!("episode-{ep}")))
            .collect();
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
