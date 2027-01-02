//! Uses wReady Script as someone would: presses its buttons by name, fills in its boxes, and
//! then looks at the files. The window is the real one, on a screen nobody sees, with a small
//! made-up script. Nothing outside a temporary folder is read or changed.
//!
//!     cargo test --features screens
//!
//! It needs `Xvfb` (the package xorg-x11-server-Xvfb).

use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// Each window is a small web browser, so only a few are open at the same time.
static OPEN: Mutex<usize> = Mutex::new(0);
static CLOSED: Condvar = Condvar::new();
const AT_ONCE: usize = 4;

fn open() -> MutexGuard<'static, usize> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

const COMPUTER: &str = "1500x1000";
const PHONE: &str = "412x860";

/// The app with a script of its own. Everything is gone when dropped.
struct App {
    folder: PathBuf,
    size: String,
    display: String,
    screen: Child,
    window: Child,
    orders: Option<ChildStdin>,
    answers: Receiver<String>,
}

impl App {
    fn start(name: &str, size: &str) -> App {
        let mut now = open();
        while *now >= AT_ONCE {
            now = CLOSED.wait(now).unwrap_or_else(PoisonError::into_inner);
        }
        *now += 1;
        drop(now);

        let folder =
            std::env::temp_dir().join(format!("wready-screen-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        for inside in ["home", "run", "state"] {
            fs::create_dir_all(folder.join(inside)).unwrap();
        }
        script(&folder);
        // Saved PDFs aren't opened during a test
        let opener = folder.join("bin/xdg-open");
        fs::create_dir_all(folder.join("bin")).unwrap();
        fs::write(&opener, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&opener, fs::Permissions::from_mode(0o755)).unwrap();

        let mut screen = Command::new("Xvfb")
            .args(["-displayfd", "1", "-screen", "0", "1600x1100x24"])
            .args(["-nolisten", "tcp"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("Xvfb is needed for a screen nobody sees");
        let mut number = String::new();
        BufReader::new(screen.stdout.take().unwrap())
            .read_line(&mut number)
            .unwrap();
        let display = format!(":{}", number.trim());
        let (window, orders, answers) = App::window(&folder, &display, size);
        let app = App {
            folder,
            size: size.into(),
            display,
            screen,
            orders,
            window,
            answers,
        };
        app.sees("The shed is dark.");
        app
    }

    fn window(
        folder: &Path,
        display: &str,
        size: &str,
    ) -> (Child, Option<ChildStdin>, Receiver<String>) {
        let mut window = Command::new(env!("CARGO_BIN_EXE_wready-script"))
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .env("DISPLAY", display)
            .env("GDK_BACKEND", "x11")
            .env("NO_AT_BRIDGE", "1")
            .env("WEBKIT_DISABLE_COMPOSITING_MODE", "1")
            .env("HOME", folder.join("home"))
            .env("PATH", folder.join("bin"))
            .env("XDG_RUNTIME_DIR", folder.join("run"))
            .env("XDG_STATE_HOME", folder.join("state"))
            .env("WREADY_DIR", folder.join("wReady"))
            .env("WREADY_SCREEN", size)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(File::create(folder.join("messages")).unwrap())
            .spawn()
            .unwrap();
        let (tell, answers) = channel();
        let lines = BufReader::new(window.stdout.take().unwrap()).lines();
        std::thread::spawn(move || {
            for line in lines.map_while(Result::ok) {
                if tell.send(line).is_err() {
                    return;
                }
            }
        });
        let orders = window.stdin.take();
        (window, orders, answers)
    }

    /// Ends the app without warning, as Android does, and opens it again. What was typed is
    /// in its file by then, `last` included.
    #[track_caller]
    fn ended_after(&mut self, last: &str) {
        let end = Instant::now() + Duration::from_secs(6);
        while !self.drafts().contains(last) {
            assert!(Instant::now() < end, "the drafts say: {}", self.drafts());
            std::thread::sleep(Duration::from_millis(25));
        }
        self.window.kill().unwrap();
        self.window.wait().unwrap();
        (self.window, self.orders, self.answers) =
            App::window(&self.folder, &self.display, &self.size);
        self.sees("The shed is dark.");
    }
    fn drafts(&self) -> String {
        fs::read_to_string(self.folder.join("state/wready-script/drafts")).unwrap_or_default()
    }

    /// Does one thing in the window, which waits up to six seconds until it can.
    #[track_caller]
    fn act(&self, step: &str, words: Value) -> Value {
        let words = words.as_array().unwrap().iter().map(Value::to_string);
        let call = format!("{step}({})", words.collect::<Vec<_>>().join(", "));
        // Dioxus loses the answer if the browser throws `dioxus` away too soon, so it is kept
        let script = format!(
            "window.step = dioxus;\n{}\nreturn await {call};",
            include_str!("page.js")
        );
        let mut orders = self.orders.as_ref().unwrap();
        writeln!(orders, "{}", Value::String(script)).unwrap();
        let answer = self.answers.recv_timeout(Duration::from_secs(30));
        let answer: Value = match answer {
            Ok(line) => serde_json::from_str(&line).unwrap(),
            Err(_) => {
                let messages = fs::read_to_string(self.folder.join("messages"));
                panic!("{call}: the window doesn't answer. {messages:?}")
            }
        };
        match answer.get("ok") {
            Some(value) => value.clone(),
            None => panic!("{call}: {}", answer["error"].as_str().unwrap_or_default()),
        }
    }

    #[track_caller]
    fn press(&self, button: &str) {
        self.act("press", json!([button]));
    }
    /// Presses a button in one part of the window: a panel, or the scene with that title.
    #[track_caller]
    fn press_in(&self, part: &str, button: &str) {
        self.act("press", json!([button, part]));
    }
    #[track_caller]
    fn fill(&self, label: &str, text: &str) {
        self.act("fill", json!([label, text]));
    }
    #[track_caller]
    fn choose(&self, label: &str, choice: &str) {
        self.act("choose", json!([label, choice]));
    }
    #[track_caller]
    fn tick(&self, label: &str) {
        self.act("tick", json!([label]));
    }
    #[track_caller]
    fn sees(&self, text: &str) {
        self.act("sees", json!([text]));
    }
    #[track_caller]
    fn gone(&self, text: &str) {
        self.act("gone", json!([text]));
    }
    #[track_caller]
    fn value(&self, label: &str) -> String {
        let value = self.act("value", json!([label]));
        value.as_str().unwrap_or_default().to_string()
    }
    #[track_caller]
    fn key(&self, key: &str) {
        self.act("key", json!([key]));
    }
    #[track_caller]
    fn write(&self, scene: &str, text: &str) {
        self.act("write", json!([scene]));
        self.act("type", json!([text]));
    }

    fn path(&self, file: &str) -> PathBuf {
        self.folder.join("wReady/src/content/scripts").join(file)
    }
    /// The text of a file of the script, or nothing when it isn't there.
    fn file(&self, file: &str) -> String {
        fs::read_to_string(self.path(file)).unwrap_or_default()
    }
    /// Waits until there are this many notes on scenes.
    #[track_caller]
    fn saved_notes(&self, count: usize) {
        let end = Instant::now() + Duration::from_secs(6);
        while written_down(self, "notes").len() != count {
            assert!(Instant::now() < end, "{:?}", written_down(self, "notes"));
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    /// Waits until a file is as it should be. Saving takes a moment.
    #[track_caller]
    fn saved(&self, file: &str, right: impl Fn(&str) -> bool) {
        let end = Instant::now() + Duration::from_secs(6);
        while !right(&self.file(file)) {
            assert!(Instant::now() < end, "{file} says:\n{}", self.file(file));
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // The app closes itself when nobody can tell it anything any more
        self.orders = None;
        let end = Instant::now() + Duration::from_secs(3);
        while matches!(self.window.try_wait(), Ok(None)) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        for program in [&mut self.window, &mut self.screen] {
            let _ = program.kill();
            let _ = program.wait();
        }
        let _ = fs::remove_dir_all(&self.folder);
        *open() -= 1;
        CLOSED.notify_one();
    }
}

const JIMMY: &str = "cold-water/characters/jimmy.md";
const SHED: &str = "cold-water/scenes/episode-1/s1-shed.mdx";

/// A series of two episodes with a few people in it.
fn script(folder: &Path) {
    let scene = |title: &str, number: u32, episode: u32, text: &str| {
        format!(
            "---\ntitle: \"{title}\"\nsceneNumber: {number}\nepisode: \"cold-water/episode-{episode}\"\n---\n\n{text}\n"
        )
    };
    let person = |name: &str, facts: &str, text: &str| {
        let cue = name.to_uppercase();
        format!("---\nname: \"{name}\"\ndialogue_name: \"{cue}\"\n{facts}---\n\n{text}\n")
    };
    let files = [
        ("about.mdx", "---\ntitle: \"Cold Water\"\n---\n".to_string()),
        (
            "scenes/episode-1/s1-shed.mdx",
            scene(
                "Shed",
                1,
                1,
                "s-INT. SHED - DAY\n\na-The shed is dark.\n\nc-JIMMY\nd-Where is the ladder?\n\nc-GARY\nd-Not here.",
            ),
        ),
        (
            "scenes/episode-1/s2-roof.mdx",
            scene("Roof", 2, 1, "s-EXT. ROOF - DAY\n\na-Wind."),
        ),
        (
            "scenes/episode-2/s3-yard.mdx",
            scene("Yard", 3, 2, "s-EXT. YARD - NIGHT\n\na-A dog barks."),
        ),
        (
            "characters/jimmy.md",
            person("Jimmy", "age: 38\n", "## Notes\n\n- Always late."),
        ),
        ("characters/gary.md", person("Gary", "", "## Motivations\n\nMoney.")),
        (
            "characters/mia.md",
            person("Mia", "age:\n  act_1: 25\n  act_2: 26\n", ""),
        ),
        ("locations/shed.md", "---\nname: \"Shed\"\n---\n\nSmells of tar.\n".into()),
        (
            "threads/the-ladder.md",
            "---\ntitle: \"The ladder\"\nscenes:\n  - scene: \"cold-water/episode-1/s1-shed\"\n    effect: opens\n---\n".into(),
        ),
    ];
    let root = folder.join("wReady/src/content/scripts/cold-water");
    for (file, text) in files {
        let file = root.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
}

#[test]
fn a_quote_goes_in_its_own_part_and_can_be_undone() {
    let app = App::start("quote", COMPUTER);
    let before = app.file(JIMMY);
    app.press("Characters");
    app.press_in("Characters, locations and ideas", "Jimmy");
    app.press("Quote");
    app.press("Add");
    app.sees("Write what they say first.");
    app.fill("Something Jimmy says", "I was never here.");
    app.fill("When, or to whom (optional)", "to Bob, on the roof");
    app.press("Add");
    app.saved(JIMMY, |text| {
        text.starts_with(before.trim_end()) && text.contains("## Quotes")
    });
    let after = app.file(JIMMY);
    assert!(after.contains("I was never here."), "{after}");
    assert!(after.contains("to Bob, on the roof"), "{after}");
    app.press_in("Characters, locations and ideas", "Undo");
    app.saved(JIMMY, |text| text == before);
}

#[test]
fn an_age_must_be_a_number() {
    let app = App::start("age", COMPUTER);
    let before = app.file(JIMMY);
    app.press("Characters");
    app.press_in("Characters, locations and ideas", "Jimmy");
    app.press("Age 38");
    assert_eq!(app.value("Age"), "38");
    app.fill("Age", "blue");
    app.press("Save");
    app.sees("whole number");
    assert_eq!(app.file(JIMMY), before);
    app.fill("Age", "39");
    app.press("Save");
    app.saved(JIMMY, |text| text == before.replace("38", "39"));
    app.sees("Age 39");

    // Someone who grows older during the script
    app.press("‹ Characters");
    app.press_in("Characters, locations and ideas", "Mia");
    app.press("Detail");
    app.choose("Detail", "Age");
    app.fill("Age in Act 2", "27");
    app.press("Save");
    app.saved("cold-water/characters/mia.md", |text| {
        text.contains("act_1: 25") && text.contains("act_2: 27")
    });
}

#[test]
fn a_relationship_waits_until_it_is_added() {
    let app = App::start("relationship", COMPUTER);
    let before = app.file(JIMMY);
    app.press("Characters");
    app.press_in("Characters, locations and ideas", "Jimmy");
    app.press("Relationship");
    app.press("Add");
    app.sees("Choose the other character first.");
    app.choose("Jimmy and", "Gary");
    app.fill("What Gary is to Jimmy", "his boss");
    app.fill("More about it (optional)", "Pays late.");
    // Closed by accident: what was typed is still there
    app.press_in("Characters, locations and ideas", "Close");
    assert_eq!(app.file(JIMMY), before);
    app.press("Characters");
    app.press_in("Characters, locations and ideas", "Jimmy");
    app.press("Relationship");
    app.choose("Jimmy and", "Gary");
    assert_eq!(app.value("What Gary is to Jimmy"), "his boss");
    assert_eq!(app.value("More about it (optional)"), "Pays late.");
    app.press("Add");
    app.saved(JIMMY, |text| {
        text.starts_with(before.trim_end())
            && text.contains("## Relationships")
            && text.contains("his boss")
            && text.contains("Pays late.")
    });
}

/// What someone typed in a form is there again when the app was ended, and is not added twice.
fn a_relationship_survives(name: &str, size: &str) {
    let mut app = App::start(name, size);
    let before = app.file(JIMMY);
    if size == PHONE {
        app.press("Panel");
        app.press_in("Beside the script", "JIMMY");
    } else {
        app.press("Characters");
        app.press_in("Characters, locations and ideas", "Jimmy");
    }
    app.press("Relationship");
    app.choose("Jimmy and", "Gary");
    app.fill("What Gary is to Jimmy", "his boss");
    app.fill("More about it (optional)", "Pays late.");
    app.ended_after("Pays late.");
    // The form is open again, with everything in it
    assert_eq!(app.value("Jimmy and"), "Gary");
    assert_eq!(app.value("What Gary is to Jimmy"), "his boss");
    assert_eq!(app.value("More about it (optional)"), "Pays late.");
    assert_eq!(app.file(JIMMY), before);
    app.press("Add");
    app.saved(JIMMY, |text| {
        text.contains("his boss") && text.contains("Pays late.")
    });
    app.sees("Added to Relationships");
    app.ended_after("\"texts\":{}");
    app.gone("Characters, locations and ideas");
    app.gone("More about it");
}

#[test]
fn a_relationship_survives_the_end_of_the_app() {
    a_relationship_survives("kept", COMPUTER);
}

#[test]
fn a_relationship_survives_the_end_of_the_app_on_a_phone() {
    a_relationship_survives("kept-phone", PHONE);
}

#[test]
fn every_form_of_a_profile_keeps_what_was_typed() {
    let mut app = App::start("kept-all", COMPUTER);
    let shelf = "Characters, locations and ideas";
    app.press("Characters");
    app.press("New character");
    app.fill("Name", "Aunt Lou");
    app.ended_after("Aunt Lou");
    assert_eq!(app.value("Name"), "Aunt Lou");
    app.press("Cancel");

    app.press_in(shelf, "Mia");
    app.press("Quote");
    app.fill("Something Mia says", "Not today.");
    app.press_in("Characters, locations and ideas", "Note");
    app.fill("Note", "Hates boats.");
    app.press("Detail");
    app.choose("Detail", "Age");
    app.fill("Age in Act 2", "27");
    app.ended_after("27");
    assert_eq!(app.value("Detail"), "Age");
    assert_eq!(app.value("Age in Act 1"), "25");
    assert_eq!(app.value("Age in Act 2"), "27");
    app.press("Save");
    app.saved("cold-water/characters/mia.md", |text| {
        text.contains("act_2: 27")
    });
    app.press_in("Characters, locations and ideas", "Note");
    assert_eq!(app.value("Note"), "Hates boats.");
    app.press("Cancel");
    app.press("Quote");
    assert_eq!(app.value("Something Mia says"), "Not today.");
    // Closed, so it stays closed, but the words are kept
    app.press_in(shelf, "Close");
    app.ended_after("\"shelf\":null");
    app.press("Characters");
    app.press_in(shelf, "Mia");
    app.press("Quote");
    assert_eq!(app.value("Something Mia says"), "Not today.");
    app.press_in("Characters, locations and ideas", "Note");
    assert_eq!(app.value("Note"), "");
}

#[test]
fn the_text_of_a_part_is_kept_and_says_when_the_file_changed() {
    let mut app = App::start("kept-part", COMPUTER);
    let text = "The text of this part. Empty it to take the part away.";
    let before = app.file(JIMMY);
    app.press("Characters");
    app.press_in("Characters, locations and ideas", "Jimmy");
    app.press("Edit Notes");
    app.fill(text, "- Always early.");
    app.ended_after("Always early.");
    assert_eq!(app.value(text), "- Always early.");
    app.gone("This part has changed");
    // The other computer writes something in the same part
    let other = before.replace("Always late.", "Always lost.");
    fs::write(app.path(JIMMY), &other).unwrap();
    app.ended_after("Always early.");
    assert_eq!(app.value(text), "- Always early.");
    app.sees("This has changed since");
    app.sees("Always lost.");
    assert_eq!(app.file(JIMMY), other);
    app.press("Save");
    app.saved(JIMMY, |text| {
        text == before.replace("Always late.", "Always early.")
    });
    app.press("Edit Notes");
    app.gone("This part has changed");
    app.fill(text, "- Never mind.");
    app.press("Cancel");
    app.press("Edit Notes");
    assert_eq!(app.value(text), "- Always early.");
}

fn a_thread_survives(name: &str, size: &str) {
    let mut app = App::start(name, size);
    if size == PHONE {
        app.press("Panel");
    } else {
        app.press_in("Scenes", "1 Shed");
    }
    app.press("Add a thread");
    app.choose("Thread", "A new thread…");
    app.fill("Name of the new thread", "The dog");
    app.choose("In this scene it", "sets up");
    app.fill("Note (optional)", "Only heard.");
    app.ended_after("Only heard.");
    assert_eq!(app.value("Thread"), "A new thread…");
    assert_eq!(app.value("Name of the new thread"), "The dog");
    assert_eq!(app.value("In this scene it"), "sets up");
    assert_eq!(app.value("Note (optional)"), "Only heard.");
    app.press_in("Beside the script", "Add");
    app.saved("cold-water/threads/the-dog.md", |text| {
        text.contains("effect: setup") && text.contains("Only heard.")
    });

    // Changing what is there already, inside the thread
    app.press("The ladder opens");
    app.press("Change");
    app.fill("Note (optional)", "It is gone.");
    app.ended_after("It is gone.");
    assert_eq!(app.value("Note (optional)"), "It is gone.");
    assert_eq!(app.value("In this scene it"), "opens");
    app.press_in("Beside the script", "Save");
    app.saved("cold-water/threads/the-ladder.md", |text| {
        text.contains("It is gone.")
    });
    app.ended_after("\"texts\":{}");
    app.gone("Note (optional)");
}

#[test]
fn a_thread_form_survives_the_end_of_the_app() {
    a_thread_survives("kept-thread", COMPUTER);
}

#[test]
fn a_thread_form_survives_the_end_of_the_app_on_a_phone() {
    a_thread_survives("kept-thread-phone", PHONE);
}

#[test]
fn a_note_can_go_under_a_part_that_is_there() {
    let app = App::start("note", COMPUTER);
    let gary = "cold-water/characters/gary.md";
    let before = app.file(gary);
    // The name beside the page opens the profile too
    app.write("Shed", "");
    app.press_in("Beside the script", "GARY");
    app.press_in("Characters, locations and ideas", "Note");
    app.fill("Note", "And to be liked.");
    app.choose("Goes under", "Motivations");
    app.press("Add");
    app.saved(gary, |text| {
        text.contains("Money.") && text.contains("And to be liked.")
    });
    assert!(app.file(gary).starts_with(before.trim_end()));
    assert!(!app.file(gary).contains("## Notes"));
}

#[test]
fn a_new_profile_can_be_undone_and_is_kept() {
    let app = App::start("profile", COMPUTER);
    app.press("Characters");
    app.press("New character");
    app.press("Make it");
    app.sees("A name is needed.");
    app.fill("Name", "Aunt Lou");
    app.press("Make it");
    let lou = "cold-water/characters/aunt-lou.md";
    app.saved(lou, |text| text.contains("Aunt Lou"));
    app.press_in("Characters, locations and ideas", "Undo");
    app.saved(lou, str::is_empty);
    let kept = app
        .folder
        .join("wReady/.backups/deleted/cold-water/characters/aunt-lou.md");
    assert!(kept.exists());
}

#[test]
fn a_location_takes_any_fact() {
    let app = App::start("location", COMPUTER);
    let shed = "cold-water/locations/shed.md";
    app.press("Characters");
    app.press("Locations");
    app.press_in("Characters, locations and ideas", "Shed");
    app.press("Detail");
    app.choose("Detail", "Something else…");
    app.fill("What it is", "Owner");
    app.fill("What it says", "Gary's uncle");
    app.press("Save");
    app.saved(shed, |text| {
        text.contains("Smells of tar.") && text.contains("Owner") && text.contains("Gary's uncle")
    });
}

/// The files with ideas or notes, with what they say.
fn written_down(app: &App, kind: &str) -> Vec<(String, String)> {
    let folder = fs::read_dir(app.path("cold-water").join(kind));
    let files = folder.into_iter().flatten().flatten().map(|file| {
        let name = file.file_name().into_string().unwrap();
        let text = fs::read_to_string(file.path()).unwrap_or_default();
        (name, text)
    });
    files.filter(|(name, _)| !name.starts_with('.')).collect()
}

fn an_idea_finds_its_place(name: &str, size: &str) {
    const SHELF: &str = "Characters, locations and ideas";
    let mut app = App::start(name, size);
    let before = app.file(JIMMY);
    app.press("Ideas");
    app.press("Keep it");
    app.sees("Write something first.");
    let label = "Write anything down. Give it a place later.";
    app.fill(label, "The dog knows");
    // Typed, but not kept when the app ends
    app.ended_after("The dog knows");
    assert_eq!(app.value(label), "The dog knows");
    app.press("Keep it");
    app.gone("Write something first.");
    let day = "202"; // The day is under it
    app.sees(day);
    assert_eq!(app.value(label), "");
    let all = written_down(&app, "ideas");
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].1, "The dog knows\n");
    let file = format!("cold-water/ideas/{}", all[0].0);

    let open = |start: &str| app.act("pressStart", json!([start, SHELF]));
    open("The dog knows");
    app.press("Edit");
    app.fill("Your idea. Empty it to delete it.", "The dog knows it all");
    app.press("Save");
    app.saved(&file, |text| text == "The dog knows it all\n");

    // To a character, and back
    app.press_in("Move it to", "Character");
    app.press("Move it");
    app.sees("Choose a character first.");
    app.choose("Which character", "Jimmy");
    app.choose("What it is", "Something they say");
    app.press("Move it");
    app.sees("Moved to the quotes of Jimmy.");
    app.saved(JIMMY, |text| text.contains("- \"The dog knows it all\""));
    assert!(written_down(&app, "ideas").is_empty());
    app.press_in(SHELF, "Undo");
    app.saved(JIMMY, |text| text == before);
    app.saved(&file, |text| text == "The dog knows it all\n");

    // To a thread that is there
    open("The dog knows it all");
    app.press_in("Move it to", "Thread");
    app.choose("Which thread", "The ladder");
    app.press("Move it");
    app.sees("Moved to the notes of the thread “The ladder”.");
    app.saved("cold-water/threads/the-ladder.md", |text| {
        text.contains("notes: \"The dog knows it all\"")
    });
    app.press_in(SHELF, "Undo");

    // To a new scene
    open("The dog knows it all");
    app.press_in("Move it to", "Scene");
    app.choose("Which scene", "A new scene without a place yet…");
    app.fill("Title of the scene (optional)", "The dog");
    app.press("Move it");
    app.sees("It is the unplaced scene “The dog” now.");
    let scene = "cold-water/scenes/the-dog.mdx";
    app.saved(scene, |text| text.contains("a-The dog knows it all"));
    app.press_in(SHELF, "Undo");
    app.saved(scene, str::is_empty);

    // To a scene that is there
    open("The dog knows it all");
    app.press_in("Move it to", "Scene");
    app.choose("Which scene", "3. Yard");
    app.press("Move it");
    app.sees("It is a note on “3. Yard” now.");
    let notes = written_down(&app, "notes");
    assert_eq!(notes.len(), 1);
    assert!(notes[0].1.contains("cold-water/episode-2/s3-yard"));
    app.press_in(SHELF, "Undo");
    app.saved(&file, |text| text == "The dog knows it all\n");
    assert!(written_down(&app, "notes").is_empty());
    open("The dog knows it all");
    app.press_in(SHELF, "Delete");
    app.sees("Deleted.");
    app.saved(&file, str::is_empty);
    app.press_in(SHELF, "Undo");
    app.saved(&file, |text| text == "The dog knows it all\n");
    app.press_in(SHELF, "Close");
    app.gone("The dog knows it all");
}

#[test]
fn an_idea_is_written_down_and_moved() {
    an_idea_finds_its_place("idea", COMPUTER);
}

#[test]
fn an_idea_is_written_down_and_moved_on_a_phone() {
    an_idea_finds_its_place("idea-phone", PHONE);
}

fn a_note_stays_with_its_words(name: &str, size: &str) {
    const SHELF: &str = "Notes on a scene";
    const WHOLE: &str = "A note on the whole scene";
    const THESE: &str = "A note on these words";
    let mut app = App::start(name, size);
    let before = app.file(SHED);
    let open = |app: &App, start: &str| app.act("pressStart", json!([start, SHELF]));

    // On the whole scene
    app.act("hold", json!(["Shed"]));
    app.press("Keep it");
    app.sees("Write something first.");
    app.fill(WHOLE, "Too short?");
    app.press("Keep it");
    app.sees("202"); // The day is under it
    assert_eq!(app.value(WHOLE), "");
    app.press_in(SHELF, "Close");
    app.press_in("Shed", "1 note");
    app.sees("Too short?");
    app.press_in(SHELF, "Close");

    // On some words, also when the app ends halfway
    app.act("pick", json!(["Shed", "ladder"]));
    app.press("Note on these words");
    app.fill(THESE, "Which one?");
    app.ended_after("Which one?");
    app.sees("ladder");
    assert_eq!(app.value(THESE), "Which one?");
    app.press("Keep it");
    let coloured = |app: &App, words: &[&str]| app.act("noted", json!([words]));
    app.sees("202");
    coloured(&app, &["ladder"]);
    app.press_in(SHELF, "Close");
    app.press_in("Shed", "2 notes");

    // Over two lines, from the end of one
    app.press_in(SHELF, "Close");
    app.act("pick", json!(["Shed", "is dark.", "JIMMY"]));
    app.press("Note on these words");
    app.press("Make it about the whole scene");
    assert_eq!(app.value(WHOLE), "");
    app.press_in(SHELF, "Close");
    app.act("pick", json!(["Shed", "is dark.", "JIMMY"]));
    app.press("Note on these words");
    app.fill(THESE, "Slower.");
    app.press("Keep it");
    app.saved_notes(3);
    coloured(&app, &["ladder", "is dark.JIMMY"]);

    // The script itself knows nothing of it
    assert_eq!(app.file(SHED), before);

    // The words can move, and go
    open(&app, "ladder");
    app.press("Show it in the script");
    if size == PHONE {
        app.gone("Which one?");
    } else {
        app.act("after", json!(["Where is the "]));
        app.act("type", json!(["old "]));
        app.saved(SHED, |text| text.contains("Where is the old ladder?"));
        coloured(&app, &["ladder", "is dark.JIMMY"]);
        app.press_in(SHELF, "‹ Notes");
        app.press_in(SHELF, "Close");
        app.act("pick", json!(["Shed", "ladder"]));
        app.act("type", json!(["rope"]));
        app.saved(SHED, |text| text.contains("Where is the old rope?"));
        coloured(&app, &["is dark.JIMMY"]);
        app.press_in("Shed", "3 notes");
        app.sees("These words aren't in the scene any more.");
        app.press_in(SHELF, "Close");
    }

    // Another text, away, and back
    app.press_in("Shed", "3 notes");
    open(&app, "Too short?");
    app.press("Edit");
    app.fill("Your note. Empty it to delete it.", "Long enough.");
    app.press("Save");
    app.sees("Long enough.");
    app.press_in(SHELF, "Delete");
    app.sees("Deleted.");
    app.saved_notes(2);
    app.press_in(SHELF, "Undo");
    app.saved_notes(3);
    app.sees("Long enough.");
    app.press_in(SHELF, "Close");

    // With its scene
    app.press_in("Shed", "Delete");
    app.sees("Undo also brings back the notes on it.");
    app.press("Undo");
    app.press_in("Shed", "3 notes");
    app.sees("Long enough.");
}

#[test]
fn a_note_is_written_on_a_scene_and_on_words() {
    a_note_stays_with_its_words("scene-note", COMPUTER);
}

#[test]
fn a_note_is_written_on_a_scene_and_on_words_on_a_phone() {
    a_note_stays_with_its_words("scene-note-phone", PHONE);
}

#[test]
fn a_thread_is_marked_beside_the_page() {
    let app = App::start("thread", COMPUTER);
    let ladder = "cold-water/threads/the-ladder.md";
    let before = app.file(ladder);
    app.press_in("Scenes", "2 Roof");
    app.press("Add a thread");
    app.choose("Thread", "The ladder");
    app.choose("In this scene it", "closes");
    app.fill("Note (optional)", "It was on the roof.");
    app.press_in("Beside the script", "Add");
    app.saved(ladder, |text| {
        text.contains("cold-water/episode-1/s2-roof")
            && text.contains("effect: closes")
            && text.contains("It was on the roof.")
    });
    assert!(app.file(ladder).contains("cold-water/episode-1/s1-shed"));
    assert_ne!(app.file(ladder), before);
}

#[test]
fn typing_is_saved_as_a_script() {
    let app = App::start("typing", COMPUTER);
    let before = app.file(SHED);
    app.write("Shed", " Go away.");
    app.key("Enter");
    app.act("type", json!(["He leaves."]));
    app.press("Action");
    app.saved(SHED, |text| {
        text.starts_with(before.trim_end())
            && text.contains("Not here. Go away.")
            && text.trim_end().ends_with("\n\na-He leaves.")
    });
    app.sees("Saved");
}

#[test]
fn a_scene_is_added_renamed_deleted_and_put_back() {
    let app = App::start("scenes", COMPUTER);
    app.press_in("Shed", "Add scene after");
    app.fill("Title", "Van");
    app.fill("Heading", "INT. VAN - DAY");
    app.press("Add scene");
    let van = "cold-water/scenes/episode-1/s2-van.mdx";
    app.saved(van, |text| text.contains("INT. VAN - DAY"));
    let roof = "cold-water/scenes/episode-1/s2-roof.mdx";
    app.saved(roof, |text| text.contains("sceneNumber: 3\n"));
    app.press_in("Van", "Delete");
    app.sees("“Van” is deleted.");
    app.saved(van, str::is_empty);
    app.saved(roof, |text| text.contains("sceneNumber: 2\n"));
    app.press("Undo");
    app.saved(van, |text| text.contains("INT. VAN - DAY"));
    app.saved(roof, |text| text.contains("sceneNumber: 3\n"));
    app.press_in("Van", "Rename");
    app.fill("Title", "Truck");
    app.press_in("Van", "Rename");
    app.saved(van, |text| text.contains("title: \"Truck\""));
    app.sees("2. Truck");
}

/// The list of scenes and episodes without a place.
const PILE: &str = "Unplaced";

#[test]
fn a_scene_is_written_first_and_placed_later() {
    let app = App::start("unplaced", COMPUTER);
    let bar = "cold-water/scenes/bar.mdx";
    app.sees("1 page");
    app.press("Add an unplaced scene");
    app.fill("Title", "Bar");
    app.fill("Heading", "int. bar - night");
    app.press("Add scene");
    app.sees("The page count and the PDF of the script leave these out");
    app.saved(bar, |text| {
        text.contains("unplaced: 1") && text.contains("INT. BAR - NIGHT")
    });
    app.write("Bar", " LATE");
    app.saved(bar, |text| text.ends_with("INT. BAR - NIGHT LATE\n"));
    // The whole series leaves it out
    app.press("All");
    app.sees("A dog barks.");
    app.gone("The page count and the PDF of the script leave these out");
    app.press_in(PILE, "Bar");
    app.press_in("Bar", "Move");
    app.sees("Where should “Bar” go?");
    app.press_in("Where it goes", "Put it before Shed");
    app.sees("“Bar” is now scene 1, in Episode 1.");
    app.saved(bar, |text| {
        text.contains("sceneNumber: 1\n")
            && text.contains("cold-water/episode-1")
            && !text.contains("unplaced")
    });
    app.saved(SHED, |text| text.contains("sceneNumber: 2\n"));
    app.press("Undo");
    app.saved(bar, |text| {
        text.contains("unplaced: 1\n") && !text.contains("episode")
    });
    app.saved(SHED, |text| text.contains("sceneNumber: 1\n"));
    // When the last one is deleted, the script is there again
    app.press_in(PILE, "Bar");
    app.press_in("Bar", "Delete");
    app.sees("“Bar” is deleted.");
    app.sees("The shed is dark.");
    app.press("Undo");
    app.sees("INT. BAR - NIGHT LATE");
}

#[test]
fn a_film_keeps_its_own_list_beside_the_unplaced_scenes() {
    let app = App::start("film", COMPUTER);
    app.press("Cold Water ▾");
    app.press("New script");
    app.fill("Title", "Long Road");
    app.choose("It is", "One film");
    app.press("Start it");
    app.gone("The shed is dark.");
    app.press("Add an unplaced scene");
    app.fill("Title", "Bar");
    app.fill("Heading", "INT. BAR - DAY");
    app.press("Add scene");
    app.sees("INT. BAR - DAY");
    app.press("1 New scene");
    app.gone("INT. BAR - DAY");
    app.press_in(PILE, "Bar");
    app.press_in("Bar", "Move");
    app.press("Put it last");
    app.sees("“Bar” is now scene 2.");
    app.saved("long-road/scenes/bar.mdx", |text| {
        text.contains("sceneNumber: 2\n") && !text.contains("episode")
    });
}

#[test]
fn an_episode_is_written_first_and_placed_later() {
    let app = App::start("episode", COMPUTER);
    let own = "cold-water/episodes/the-thailand-one.mdx";
    app.press("Add an unplaced episode");
    app.fill("Title of the episode", "The Thailand one");
    app.press("Add episode");
    app.sees("This episode has no place in the series yet.");
    app.saved(own, |text| {
        text.contains("The Thailand one") && !text.contains("episodeNumber")
    });
    app.press("Move episode");
    app.press_in("Where it goes", "Put it before Episode 2");
    app.sees("“The Thailand one” is now episode 2.");
    app.sees("Episode 2: The Thailand one");
    app.saved(own, |text| text.contains("episodeNumber: 2\n"));
    app.saved("cold-water/scenes/the-thailand-one/new-scene.mdx", |text| {
        text.contains("sceneNumber: 3\n")
    });
    app.saved("cold-water/scenes/episode-2/s3-yard.mdx", |text| {
        text.contains("sceneNumber: 4\n")
    });
    app.press("Undo");
    app.sees("This episode has no place in the series yet.");
    app.saved("cold-water/scenes/episode-2/s3-yard.mdx", |text| {
        text.contains("sceneNumber: 3\n")
    });

    app.press("Rename episode");
    app.fill("Title of the episode", "Bangkok");
    app.press("Save title");
    app.saved(own, |text| text.contains("title: \"Bangkok\""));
    // Without scenes it can go, and come back
    app.press("Delete");
    app.press("Delete episode");
    app.sees("“Bangkok” is deleted.");
    app.saved(own, str::is_empty);
    app.press("Undo");
    app.saved(own, |text| text.contains("Bangkok"));
    app.press("Add a scene");
    app.saved("cold-water/scenes/the-thailand-one/new-scene.mdx", |text| {
        text.contains("unplaced: 1\n")
    });
}

#[test]
fn a_scene_and_an_episode_can_wait_for_a_place_on_a_phone() {
    let app = App::start("unplaced-phone", PHONE);
    app.press("1. Shed");
    app.press("Add an unplaced episode");
    app.fill("Title of the episode", "The Thailand one");
    app.press("Add episode");
    app.sees("This episode has no place in the series yet.");
    app.press("Move episode");
    app.press_in("Where it goes", "Put it before Episode 1");
    app.sees("“The Thailand one” is now episode 1.");
    app.saved(SHED, |text| text.contains("sceneNumber: 2\n"));
    app.press("1. New scene");
    app.press("Add an unplaced scene");
    app.fill("Title", "Bar");
    app.press("Add scene");
    app.sees("The page count and the PDF of the script leave these out");
}

#[test]
fn another_script_can_be_started_and_left() {
    let app = App::start("scripts", COMPUTER);
    app.press("Cold Water ▾");
    app.press("New script");
    app.fill("Title", "Dry Land");
    app.choose("It is", "One film");
    app.press("Start it");
    app.gone("The shed is dark.");
    app.sees("Dry Land");
    app.saved("dry-land/about.mdx", |text| text.contains("Dry Land"));
    app.press("Dry Land ▾");
    app.press("Cold Water");
    app.sees("The shed is dark.");
}

/// The names in a folder in Downloads, once there are as many as there should be.
#[track_caller]
fn downloaded(app: &App, folder: &str, count: usize) -> Vec<String> {
    let folder = app.folder.join("home/Downloads").join(folder);
    let end = Instant::now() + Duration::from_secs(6);
    loop {
        let files = fs::read_dir(&folder).into_iter().flatten().flatten();
        let mut names: Vec<String> = files
            .map(|file| file.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        if names.len() == count {
            return names;
        }
        assert!(Instant::now() < end, "there is {names:?}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn actors_get_their_own_copies() {
    let app = App::start("copies", COMPUTER);
    app.press("PDF");
    app.sees("Saved in Downloads as “Cold Water - Episode 1.pdf”.");
    app.press("Table read");
    app.tick("JIMMY 1 line");
    app.tick("GARY 1 line");
    app.tick("GARY 1 line");
    app.press("Make this copy");
    app.sees("“Cold Water - Episode 1 - JIMMY.pdf”");
    app.press("Table read");
    app.press("One for each character (2)");
    app.sees("in the folder “Cold Water - Episode 1 - table read”");
    let copies = downloaded(&app, "Cold Water - Episode 1 - table read", 2);
    assert_eq!(
        copies,
        [
            "Cold Water - Episode 1 - GARY.pdf",
            "Cold Water - Episode 1 - JIMMY.pdf"
        ]
    );
    let read = |file: &str| fs::read(app.folder.join("home/Downloads").join(file)).unwrap();
    let plain = read("Cold Water - Episode 1.pdf");
    let jimmy = read("Cold Water - Episode 1 - JIMMY.pdf");
    assert!(plain.starts_with(b"%PDF") && jimmy.starts_with(b"%PDF"));
    assert_ne!(plain, jimmy);
}

#[test]
fn actors_get_their_own_copies_on_a_phone() {
    let app = App::start("copies-phone", PHONE);
    app.press("1. Shed");
    app.press("Copies for a table read");
    app.tick("GARY 1 line");
    app.press("Make this copy");
    app.sees("“Cold Water - Episode 1 - GARY.pdf”");
}

#[test]
fn everything_can_be_reached_on_a_phone() {
    let app = App::start("phone", PHONE);
    let before = app.file(JIMMY);
    app.press("Panel");
    app.press_in("Beside the script", "JIMMY");
    for (button, last) in [("Quote", "Add"), ("Detail", "Save"), ("Note", "Add")] {
        app.press_in("Characters, locations and ideas", button);
        app.press(last);
    }
    app.fill("Note", "Afraid of dogs.");
    app.press("Add");
    app.saved(JIMMY, |text| text.contains("Afraid of dogs."));
    app.press_in("Characters, locations and ideas", "Undo");
    app.saved(JIMMY, |text| text == before);
    app.press_in("Characters, locations and ideas", "Close");

    app.press("Panel");
    app.press("Add a thread");
    app.choose("Thread", "A new thread…");
    app.fill("Name of the new thread", "The dog");
    app.press_in("Beside the script", "Add");
    app.saved("cold-water/threads/the-dog.md", |text| {
        text.contains("The dog")
    });
}

const BESIDE: &str = "Beside the script";

/// What someone says and what is written down about how they talk, next to the script.
#[test]
fn quotes_and_lines_are_beside_the_page() {
    let app = App::start("voices", COMPUTER);
    // Another line for Jimmy, in the next scene
    app.write("Roof", "");
    app.key("Enter");
    app.press("Character");
    app.write("Roof", "JIMMY");
    app.key("Enter");
    app.write("Roof", "Good dog.");
    app.saved("cold-water/scenes/episode-1/s2-roof.mdx", |text| {
        text.contains("c-JIMMY\nd-Good dog.")
    });

    app.press_in(BESIDE, "Lines");
    app.act("near", json!(["Good dog."]));
    app.press_in(BESIDE, "Where is the ladder?");
    app.act("after", json!([""]));
    app.act("near", json!(["Where is the ladder?"]));
    // The list follows the cursor to someone else
    app.write("Shed", "");
    app.act("near", json!(["Not here."]));
    // Until someone is chosen
    app.choose("Whose", "JIMMY");
    app.act("near", json!(["Where is the ladder?"]));
    app.choose("Whose", "MIA");
    app.sees("MIA doesn't say anything in the script yet.");

    app.press_in(BESIDE, "Quotes");
    assert_eq!(app.value("Whose"), "MIA");
    app.sees("Nothing is written down about how MIA talks yet.");
    app.choose("Whose", "Whoever is speaking");
    app.sees("Nothing is written down about how GARY talks yet.");
    app.press_in(BESIDE, "Add a quote");
    app.fill("Something Gary says", "Ask my lawyer.");
    app.press("Add");
    app.saved("cold-water/characters/gary.md", |text| {
        text.contains("Ask my lawyer.")
    });
    app.press_in("Characters, locations and ideas", "Close");
    app.sees("Ask my lawyer.");
    app.press_in(BESIDE, "Scene");
    app.gone("Ask my lawyer.");
    app.sees("Threads in this scene");
}

#[test]
fn quotes_and_lines_are_in_the_panel_on_a_phone() {
    let app = App::start("voices-phone", PHONE);
    app.press("Panel");
    app.press_in(BESIDE, "Lines");
    app.choose("Whose", "GARY");
    app.press_in(BESIDE, "Not here.");
    app.gone("Whose");
    app.press("Panel");
    app.act("near", json!(["Not here."]));
    app.press_in(BESIDE, "Quotes");
    app.sees("Nothing is written down about how GARY talks yet.");
    // A profile opens over the panel, which is still there afterwards
    app.press_in(BESIDE, "Add a quote");
    app.fill("Something Gary says", "Ask my lawyer.");
    app.press("Add");
    app.press_in("Characters, locations and ideas", "Close");
    app.sees("Ask my lawyer.");
    app.press_in(BESIDE, "Close");
    app.gone("Whose");
}

const SEARCH: &str = "Search";
const ROOF: &str = "cold-water/scenes/episode-1/s2-roof.mdx";

#[test]
fn words_are_found_in_the_script_and_its_notes() {
    let app = App::start("search", COMPUTER);
    app.act("ctrl", json!(["f"]));
    app.act("inBox", json!(["Find"]));
    app.fill("Find", "LADDER");
    app.sees("1 place in 1 scene");
    app.act("coloured", json!(["found", ["ladder"]]));
    app.press_in(SEARCH, "Where is the ladder?");
    app.act("after", json!(["Where is the "]));
    app.act("coloured", json!(["found-now", ["ladder"]]));
    // What is typed there is saved, and the colour stays on the words
    app.act("type", json!(["big "]));
    app.saved(SHED, |text| text.contains("d-Where is the big ladder?"));
    app.act("coloured", json!(["found-now", ["ladder"]]));
    // A thread opens in the panel beside its first scene
    app.press_in(SEARCH, "The ladder The ladder");
    app.sees("Threads in this scene");

    app.fill("Find", "tar");
    app.sees("Not in the script.");
    app.press_in(SEARCH, "Shed Smells of tar.");
    app.press_in("Characters, locations and ideas", "Close");
    app.press_in(SEARCH, "Close");
    app.act("coloured", json!(["found", []]));
    app.press("1 Shed");
}

#[test]
fn a_search_goes_from_place_to_place() {
    let app = App::start("search-steps", COMPUTER);
    app.write("Shed", "");
    app.press("Search");
    // In every episode, from the cursor on
    app.fill("Find", "ark");
    app.sees("2 places in 2 scenes");
    app.press_in(SEARCH, "Next");
    app.act("inSight", json!(["A dog barks."]));
    app.act("coloured", json!(["found-now", ["ark"]]));
    app.act("inBox", json!(["Find"]));
    app.press_in(SEARCH, "Next");
    app.act("inSight", json!(["The shed is dark."]));
    app.press_in(SEARCH, "Previous");
    app.act("inSight", json!(["A dog barks."]));
    // Closing leaves the cursor at the last one
    app.key("Escape");
    app.act("after", json!(["A dog b"]));
    app.act("coloured", json!(["found-now", []]));
}

/// A name that is in the script twice more, once as somebody else's.
fn with_jimmy(app: &App) {
    app.write("Roof", " Jimmy waves.");
    app.key("Enter");
    app.write("Roof", "Jimmy Page waves back.");
    app.saved(ROOF, |text| text.contains("a-Jimmy Page waves back."));
}

#[test]
fn a_name_is_replaced_everywhere() {
    let app = App::start("replace", COMPUTER);
    with_jimmy(&app);
    let files = [SHED, ROOF, JIMMY].map(|file| (file, app.file(file)));
    app.press("Search");
    app.fill("Find", "jimmy");
    app.press("Replace…");
    app.fill("Replace with", "Gary");
    app.press("Replace “Jimmy” instead");
    app.gone("So this stays as it is");
    assert_eq!(app.value("Find"), "Jimmy");
    assert_eq!(app.value("Replace with"), "Gary");
    app.sees("“Gary” is already in the script, in 1 place.");
    app.fill("Replace with", "Tom");
    app.gone("is already in the script");
    app.sees("Characters 2 places in 1 file");
    app.tick("Jimmy Page waves back.");
    // Twice, as with a double click, is once
    app.act("twice", json!(["Replace in 4 places"]));
    app.sees("“Jimmy” is now “Tom” in 2 places in the script and 2 places in your notes.");
    app.saved(SHED, |text| text.contains("c-TOM\nd-Where"));
    app.saved(ROOF, |text| {
        text.contains("Wind. Tom waves.\n\na-Jimmy Page waves back.")
    });
    app.saved(JIMMY, |text| {
        text.contains("name: \"Tom\"\ndialogue_name: \"TOM\"")
    });
    assert_eq!(app.value("Find"), "Tom");
    app.sees("2 places in 2 scenes");
    app.press("Undo");
    for (file, text) in files {
        app.saved(file, |now| now == text);
    }
    app.sees("Not in the script.");
}

#[test]
fn words_are_found_and_replaced_on_a_phone() {
    let app = App::start("search-phone", PHONE);
    app.press("1. Shed");
    app.press_in("Scenes", "Search");
    app.fill("Find", "ark");
    app.press_in(SEARCH, "A dog barks.");
    app.act("inSight", json!(["A dog barks."]));
    app.press_in("Places found", "Next");
    app.act("inSight", json!(["The shed is dark."]));
    app.sees("1 of 2");
    app.press_in("Places found", "1 of 2");
    app.press("Replace…");
    app.fill("Find", "Jimmy");
    app.fill("Replace with", "Tom");
    app.press_in(SEARCH, "Replace in 3 places");
    app.saved(SHED, |text| text.contains("c-TOM"));
    app.press("Undo");
    app.saved(SHED, |text| text.contains("c-JIMMY"));
    app.press_in(SEARCH, "Close");
    app.gone("Find");
    app.press("1. Shed");
}
