//! What the window looks like: the bar, the list of scenes, and the script on its page.

use dioxus::prelude::*;

use crate::blocks::Kind;
use crate::files::{Episode, EpisodePlace, UNPLACED};
use crate::finder::Finder;
use crate::insight::{Effect, Moment, Place, Speaker, ThreadHere};
use crate::profiles::Sort;
use crate::shelf::{Kept, Shelf};
use crate::state::{App, Drawer, Form, Health, Mark, Marking, Moving, Row, Tab, Topic, in_view};
use crate::voice::{Voices, Whose};

const KINDS: [(Kind, &str, &str); 6] = [
    (Kind::Scene, "scene", "Scene"),
    (Kind::Action, "action", "Action"),
    (Kind::Character, "character", "Character"),
    (Kind::Parenthetical, "parenthetical", "(…)"),
    (Kind::Dialogue, "dialogue", "Dialogue"),
    (Kind::Transition, "transition", "Transition"),
];

/// The outline of the script. Typing doesn't change it, so it doesn't redraw the script.
#[derive(Clone, Copy)]
pub struct Outline(pub Memo<Vec<Row>>);

impl Row {
    /// Its number and title. A scene without a place has only its title.
    pub fn label(&self) -> String {
        if self.episode == UNPLACED {
            return self.title.clone();
        }
        format!("{}. {}", self.number, self.title)
    }
}

/// The episodes in order, each with its scenes. Those without a place come after the others,
/// and the scenes that are in none are last. A film is one nameless episode.
fn by_episode(app: App, rows: &[Row]) -> Vec<(Episode, Vec<Row>)> {
    let list = |id: &str, title: &str| Episode {
        id: id.into(),
        title: title.into(),
        number: None,
    };
    let film = app.film.read().then(|| list("", ""));
    let episodes = app.episodes.read();
    let unplaced = list(UNPLACED, "Unplaced scenes");
    film.into_iter()
        .chain(episodes.iter().cloned())
        .chain([unplaced])
        .map(|episode| {
            let own = rows.iter().filter(|row| row.episode == episode.id);
            let own = own.cloned().collect();
            (episode, own)
        })
        .collect()
}

#[component]
pub fn Root() -> Element {
    #[cfg(all(feature = "screens", not(target_os = "android")))]
    use_future(crate::driver::obey);
    let mut opened = use_signal(|| App::open().map_err(|error| format!("{error:#}")));
    match opened.read().clone() {
        Ok(app) => rsx! { Editor { app: Same(app) } },
        Err(error) => rsx! {
            Broken { error, again: move |()| opened.set(App::open().map_err(|error| format!("{error:#}"))) }
        },
    }
}

#[component]
fn Broken(error: String, again: EventHandler) -> Element {
    // Coming back from giving permission, or from Syncthing, is a reason to look again
    use_future(move || async move {
        let returned = "await new Promise((done) => document.addEventListener('visibilitychange', () => document.hidden || done())); return 1";
        while document::eval(returned).join::<u8>().await.is_ok() {
            again.call(());
        }
    });
    let place = if cfg!(target_os = "android") {
        "Either the script hasn't been copied to this phone yet, or wReady isn't allowed to use all files. Syncthing puts the script in the wReady folder. The permission is in Settings, under Apps, wReady Script, Permissions, Files."
    } else {
        "It looks for the wReady folder in Projects, in your home folder."
    };
    rsx! {
        div { class: "broken",
            h1 { "wReady can't open your script" }
            p { "{place}" }
            p { class: "broken-detail", "{error}" }
            button { r#type: "button", onclick: move |_| again.call(()), "Try again" }
        }
    }
}

/// The app never changes identity while the window is open.
#[derive(Clone, Copy)]
struct Same(App);
impl PartialEq for Same {
    fn eq(&self, _: &Same) -> bool {
        true
    }
}

#[component]
fn Editor(app: Same) -> Element {
    let app = use_context_provider(|| app.0);
    let rows = use_memo(move || app.rows());
    use_context_provider(|| Outline(rows));
    use_future(move || app.listen());
    use_hook(|| crate::window::prepare(app));
    use_effect(move || app.remember_forms());
    use_effect(move || app.show_spots());
    rsx! {
        Bar {}
        Scripts {}
        Copies {}
        SceneList {}
        Finder {}
        Script {}
        Beside {}
        Shelf {}
        Message {}
    }
}

/// The name of the script. It opens the list of all of them.
#[component]
fn Title() -> Element {
    let app = use_context::<App>();
    let open = app.drawer.read().as_ref() == Some(&Drawer::Scripts);
    rsx! {
        button {
            r#type: "button",
            class: "bar-title",
            title: "Open another script, or start a new one",
            aria_expanded: open,
            onclick: move |_| app.list_scripts(),
            span { "{app.title}" }
            span { aria_hidden: "true", "▾" }
        }
    }
}

/// Every script, and a form for a new one.
#[component]
fn Scripts() -> Element {
    let app = use_context::<App>();
    if app.drawer.read().as_ref() != Some(&Drawer::Scripts) {
        return rsx! {};
    }
    rsx! {
        div { class: "scripts-back", onclick: move |_| app.close_drawer() }
        nav { class: "scripts", "data-open": "true", aria_label: "Scripts",
            div { class: "on-phone drawer-top",
                strong { "Scripts" }
                button { r#type: "button", onclick: move |_| app.close_drawer(), "Close" }
            }
            for (id , title) in app.scripts.read().iter().cloned() {
                button {
                    key: "{id}",
                    r#type: "button",
                    class: "scripts-one",
                    aria_current: if *app.project.read() == id { "true" },
                    onclick: move |_| app.open_script(id.clone()),
                    "{title}"
                }
            }
            NewScript {}
        }
    }
}

/// Makes the copies for a table read.
#[component]
fn Copies() -> Element {
    let app = use_context::<App>();
    if app.drawer.read().as_ref() != Some(&Drawer::Copies) {
        return rsx! {};
    }
    rsx! {
        div { class: "scripts-back", onclick: move |_| app.close_drawer() }
        CopiesOpen {}
    }
}

#[component]
fn CopiesOpen() -> Element {
    let app = use_context::<App>();
    let parts = use_memo(move || app.parts());
    let mut chosen = use_signal(Vec::<String>::new);
    let everyone = parts.read().lines.clone();
    let what = match app.view_name() {
        None => "the script".to_string(),
        Some((name, _)) if name.starts_with("Episode ") => name,
        Some((_, name)) => match app.view.read().as_str() {
            "" | UNPLACED => format!("the {}", name.to_lowercase()),
            _ => format!("“{name}”"),
        },
    };
    // One click makes them all, so it says how many
    let all = everyone.len();
    rsx! {
        div { class: "scripts copies", "data-open": "true", role: "dialog", aria_label: "Table read",
            div { class: "drawer-top copies-top",
                strong { "Table read" }
                button { r#type: "button", onclick: move |_| app.close_drawer(), "Close" }
            }
            if everyone.is_empty() {
                p { "Nobody speaks in {what} yet." }
            } else {
                p { "Makes a PDF of {what} with one actor's lines highlighted. Pick everyone that actor reads." }
                for (name , lines) in everyone {
                    label { key: "{name}", class: "copies-one",
                        input {
                            r#type: "checkbox",
                            onchange: {
                                let name = name.clone();
                                move |event: Event<FormData>| {
                                    chosen.write().retain(|other| *other != name);
                                    if event.checked() {
                                        chosen.write().push(name.clone());
                                    }
                                }
                            },
                        }
                        span { "{name}" }
                        span { if lines == 1 { "1 line" } else { "{lines} lines" } }
                    }
                }
                div { class: "copies-make",
                    button {
                        r#type: "button",
                        disabled: chosen.read().is_empty(),
                        onclick: move |_| app.copy_for(chosen.peek().clone()),
                        "Make this copy"
                    }
                    button { r#type: "button", onclick: move |_| app.copy_for_each(), "One for each character ({all})" }
                }
            }
        }
    }
}

#[component]
fn NewScript() -> Element {
    let app = use_context::<App>();
    let mut asking = use_signal(|| false);
    if !asking() {
        return rsx! {
            button { r#type: "button", class: "scripts-new", onclick: move |_| asking.set(true), "New script" }
        };
    }
    rsx! {
        form {
            class: "mark-form",
            onsubmit: move |event| {
                event.prevent_default();
                app.new_script(typed(&event, "title"), typed(&event, "kind") == "series");
            },
            label {
                "Title"
                input { name: "title", required: true, onmounted: focus }
            }
            label {
                "It is"
                select { name: "kind",
                    option { value: "series", "A series with episodes" }
                    option { value: "film", "One film" }
                }
            }
            div {
                button { r#type: "submit", "Start it" }
                button { r#type: "button", onclick: move |_| asking.set(false), "Cancel" }
            }
        }
    }
}

#[component]
fn Episodes() -> Element {
    let app = use_context::<App>();
    if *app.film.read() {
        return rsx! {};
    }
    let view = app.view.read().clone();
    let episodes = app.episodes.read();
    let views = episodes.iter().filter(|episode| episode.number.is_some());
    let views = views.map(|episode| (episode.name(), episode.full_name(), episode.id.clone()));
    let all = ("All".into(), "The whole series".into(), String::new());
    rsx! {
        nav { class: "bar-episodes", aria_label: "Episodes",
            for (name , title , episode) in views.chain([all]) {
                button {
                    key: "{episode}",
                    r#type: "button",
                    aria_pressed: episode == view,
                    aria_label: "{name}",
                    title,
                    onclick: move |_| app.show(episode.clone()),
                    if let Some(number) = name.strip_prefix("Episode ") {
                        span { class: "bar-word", "Episode " }
                        "{number}"
                    } else {
                        "{name}"
                    }
                }
            }
        }
    }
}

#[component]
fn Bar() -> Element {
    let app = use_context::<App>();
    let Outline(rows) = use_context();
    let mut drawer = app.drawer;
    let here = use_memo(move || {
        let at = app.at.read();
        let row = at
            .as_ref()
            .and_then(|at| rows.read().iter().find(|row| row.id == at.id).cloned());
        row.map_or("Scenes".into(), |row| row.label())
    });
    let health = use_memo(move || app.health());
    let pages = use_memo(move || app.page_count());
    let kind = use_memo(move || app.at.read().as_ref().map(|at| at.kind));
    let shelf = use_memo(move || app.shelf.read().as_ref().map(|shelf| shelf.topic.clone()));
    let searching = use_memo(move || app.search.read().is_some());
    let people = matches!(*shelf.read(), Some(Topic::Profiles(_)));
    let ideas = *shelf.read() == Some(Topic::Ideas);
    let (health, status) = health();
    let state = match health {
        Health::Saved => "saved",
        Health::Busy => "busy",
        Health::Problem => "problem",
    };
    let pages = match pages() {
        1 => "1 page".to_string(),
        pages => format!("{pages} pages"),
    };
    rsx! {
        header { class: "bar",
            Title {}
            button { r#type: "button", class: "on-phone bar-here", onclick: move |_| drawer.set(Some(Drawer::Scenes)), "{here}" }
            Episodes {}
            div { class: "bar-kinds", role: "group", aria_label: "Kind of line",
                for (value , code , name) in KINDS {
                    // The typing area handles the click, so the cursor stays in the script
                    button {
                        r#type: "button",
                        "data-kind": code,
                        aria_pressed: kind() == Some(value),
                        title: "Tab goes to the next kind",
                        "{name}"
                    }
                }
                button { r#type: "button", class: "on-phone", "data-travel": "undo", "Undo" }
                button { r#type: "button", class: "on-phone", "data-travel": "redo", "Redo" }
            }
            span { class: "bar-pages", title: "Printed pages, without the title page", "{pages}" }
            button { r#type: "button", class: "bar-pdf", title: "Save a PDF in Downloads and open it (Ctrl+P)", onclick: move |_| app.pdf(), "PDF" }
            button { r#type: "button", class: "bar-pdf", title: "Save copies with an actor's lines highlighted", onclick: move |_| drawer.set(Some(Drawer::Copies)), "Table read" }
            button { r#type: "button", class: "bar-pdf", title: "Find words, or replace a name everywhere (Ctrl+F)", aria_expanded: searching(), onclick: move |_| if searching() { app.close_search() } else { app.find(None) }, "Search" }
            button { r#type: "button", class: "bar-people", aria_expanded: people, onclick: move |_| app.list(Topic::Profiles(Sort::Character)), "Characters" }
            button { r#type: "button", class: "bar-people", title: "Write anything down and give it a place later", aria_expanded: ideas, onclick: move |_| app.list(Topic::Ideas), "Ideas" }
            span { class: "bar-status", role: "status", "data-state": state, "{status}" }
            button { r#type: "button", class: "on-phone", onclick: move |_| drawer.set(Some(Drawer::Beside)), "Panel" }
        }
    }
}

#[component]
fn SceneList() -> Element {
    let app = use_context::<App>();
    let Outline(rows) = use_context();
    let mut drawer = app.drawer;
    let searching = use_memo(move || app.search.read().is_some());
    let view = app.view.read().clone();
    let film = *app.film.read();
    let groups = by_episode(app, &rows.read());
    if let Some(moving) = app.moving.read().clone() {
        return rsx! { MoveList { moving, groups } };
    }
    // The way back to a film from its unplaced scenes is its own list
    let listed = |episode: &Episode| {
        episode.id != UNPLACED && (film || in_view(&app.episodes.read(), &view, &episode.id))
    };
    rsx! {
        nav {
            class: "scenes",
            "data-behind": searching(),
            "data-open": app.drawer.read().as_ref() == Some(&Drawer::Scenes),
            aria_label: "Scenes",
            div { class: "on-phone drawer-top",
                Title {}
                button { r#type: "button", onclick: move |_| app.find(None), "Search" }
                button { r#type: "button", onclick: move |_| app.close_drawer(), "Close" }
            }
            div { class: "on-phone", Episodes {} }
            for (episode , scenes) in groups.iter().filter(|(episode, _)| listed(episode)) {
                if !film && (view.is_empty() || episode.number.is_none()) {
                    h2 { "{episode.full_name()}" }
                }
                for row in scenes.iter().cloned() {
                    SceneLink { key: "{row.id}", row }
                }
            }
            if !film {
                button { r#type: "button", class: "scenes-episode", onclick: move |_| app.new_episode(String::new()), "Add an episode" }
            }
            Unplaced { groups: groups.clone() }
            button { r#type: "button", class: "on-phone drawer-pdf", onclick: move |_| { app.close_drawer(); app.pdf() }, "Save a PDF of what's in view" }
            button { r#type: "button", class: "on-phone drawer-pdf", onclick: move |_| drawer.set(Some(Drawer::Copies)), "Copies for a table read" }
        }
    }
}

#[component]
fn SceneLink(row: Row) -> Element {
    let app = use_context::<App>();
    let current = app.at.read().as_ref().is_some_and(|at| at.id == row.id);
    rsx! {
        button {
            r#type: "button",
            "data-link": "{row.id}",
            aria_current: if current { "true" },
            onclick: move |_| app.visit(&row.id),
            span { class: "scenes-number", if row.episode != UNPLACED { "{row.number}" } }
            span {
                "{row.title}"
                if row.spare || row.conflict {
                    strong { " · two versions" }
                }
                if row.notes > 0 {
                    small { " · {how_many(row.notes)}" }
                }
            }
        }
    }
}

fn how_many(notes: usize) -> String {
    match notes {
        1 => "1 note".into(),
        notes => format!("{notes} notes"),
    }
}

/// The scenes and the episodes that have no place in the script yet.
#[component]
fn Unplaced(groups: Vec<(Episode, Vec<Row>)>) -> Element {
    let app = use_context::<App>();
    let mut form = app.form;
    let film = *app.film.read();
    let open = form.read().clone();
    let view = app.view.read().clone();
    let loose = groups.iter().filter(|(episode, _)| episode.id == UNPLACED);
    let loose = loose.flat_map(|(_, scenes)| scenes.iter().cloned());
    let episodes = groups.iter().filter(|(episode, _)| {
        episode.number.is_none() && !episode.id.is_empty() && episode.id != UNPLACED
    });
    rsx! {
        div { class: "scenes-unplaced", role: "group", aria_label: "Unplaced",
            h2 { "Unplaced" }
            for row in loose {
                SceneLink { key: "{row.id}", row }
            }
            for (episode , scenes) in episodes.cloned() {
                button {
                    key: "{episode.id}",
                    r#type: "button",
                    class: "scenes-draft",
                    aria_label: "{episode.name()}",
                    aria_current: if view == episode.id { "true" },
                    onclick: move |_| app.show(episode.id.clone()),
                    span { "{episode.name()}" }
                    small { if scenes.len() == 1 { "episode, 1 scene" } else { "episode, {scenes.len()} scenes" } }
                }
            }
            if open == Some(Form::NewUnplaced) {
                form {
                    class: "mark-form",
                    onsubmit: move |event| {
                        event.prevent_default();
                        app.add_scene(None, typed(&event, "title"), typed(&event, "heading"));
                    },
                    label {
                        "Title"
                        input { name: "title", onmounted: focus }
                    }
                    label {
                        "Heading"
                        input { name: "heading", placeholder: "INT. PLACE - DAY" }
                    }
                    div {
                        button { r#type: "submit", "Add scene" }
                        button { r#type: "button", onclick: move |_| form.set(None), "Cancel" }
                    }
                }
            } else if open == Some(Form::NewUnplacedEpisode) {
                form {
                    class: "mark-form",
                    onsubmit: move |event| {
                        event.prevent_default();
                        app.new_episode(typed(&event, "title"));
                    },
                    label {
                        "Title of the episode"
                        input { name: "title", required: true, pattern: ".*\\S.*", onmounted: focus }
                    }
                    div {
                        button { r#type: "submit", "Add episode" }
                        button { r#type: "button", onclick: move |_| form.set(None), "Cancel" }
                    }
                }
            } else {
                button { r#type: "button", class: "scenes-episode", onclick: move |_| form.set(Some(Form::NewUnplaced)), "Add an unplaced scene" }
                if !film {
                    button { r#type: "button", class: "scenes-episode", onclick: move |_| form.set(Some(Form::NewUnplacedEpisode)), "Add an unplaced episode" }
                }
            }
        }
    }
}

/// The list while something moves: every place where it can go.
#[component]
fn MoveList(moving: Moving, groups: Vec<(Episode, Vec<Row>)>) -> Element {
    let app = use_context::<App>();
    let mut own = app.moving;
    let title = match &moving {
        Moving::Scene(id) => {
            let mut rows = groups.iter().flat_map(|(_, rows)| rows);
            rows.find(|row| row.id == *id).map(|row| row.title.clone())
        }
        Moving::Episode(id) => {
            let mut episodes = groups.iter().map(|(episode, _)| episode);
            let episode = episodes.find(|episode| episode.id == *id);
            episode.map(Episode::full_name)
        }
    };
    let title = title.unwrap_or_default();
    rsx! {
        nav { class: "scenes", "data-open": "true", aria_label: "Where it goes",
            p { class: "scenes-moving", "Where should “{title}” go?" }
            button { r#type: "button", class: "scenes-cancel", onclick: move |_| own.set(None), "Cancel" }
            match moving {
                Moving::Scene(id) => rsx! {
                    for (episode , scenes) in groups {
                        if !episode.id.is_empty() {
                            h2 { "{episode.full_name()}" }
                        }
                        Places { list: if episode.id.is_empty() { String::new() } else { episode.full_name() }, episode: episode.id, scenes, moving: id.clone() }
                    }
                },
                Moving::Episode(id) => rsx! {
                    EpisodePlaces { episodes: groups.into_iter().map(|(episode, _)| episode).collect::<Vec<_>>(), moving: id }
                },
            }
        }
    }
}

/// The episodes that have a place, with the places between them.
#[component]
fn EpisodePlaces(episodes: Vec<Episode>, moving: String) -> Element {
    let app = use_context::<App>();
    let placed: Vec<Episode> = episodes
        .into_iter()
        .filter(|episode| episode.number.is_some())
        .collect();
    let from = placed.iter().position(|episode| episode.id == moving);
    let button = |place: EpisodePlace, text: &'static str, name: String| {
        let id = moving.clone();
        rsx! {
            button {
                r#type: "button",
                class: "place",
                aria_label: name,
                onclick: move |_| app.move_episode(id.clone(), place.clone()),
                "{text}"
            }
        }
    };
    let place = |index: usize| {
        // Right before and after itself is where it is now
        if from.is_some_and(|from| index == from || index == from + 1) {
            return rsx! {};
        }
        let (place, name) = match placed.get(index) {
            Some(next) => (
                EpisodePlace::Before(next.id.clone()),
                format!("Put it before {}", next.full_name()),
            ),
            None => (EpisodePlace::Last, "Put it last".to_string()),
        };
        button(place, "Put it here", name)
    };
    rsx! {
        {place(0)}
        for (index , episode) in placed.iter().enumerate() {
            div { class: "scenes-row", "data-moving": episode.id == moving,
                span { class: "scenes-number", "{index + 1}" }
                span { if episode.title.is_empty() { "{episode.name()}" } else { "{episode.title}" } }
            }
            {place(index + 1)}
        }
        if from.is_some() {
            h2 { "Unplaced" }
            {button(EpisodePlace::None, "Take it out of the order", "Take it out of the order".into())}
        }
    }
}

/// The scenes of an episode with the places between them where the moving scene can go.
#[component]
fn Places(list: String, episode: String, scenes: Vec<Row>, moving: String) -> Element {
    let app = use_context::<App>();
    let from = scenes.iter().position(|row| row.id == moving);
    let place = |index: usize| {
        // Right before and after itself is where it is now
        if from.is_some_and(|from| index == from || index == from + 1) {
            return rsx! {};
        }
        let (id, episode) = (moving.clone(), episode.clone());
        let before = scenes.get(index).map(|row| row.id.clone());
        let name = match scenes.get(index) {
            Some(next) => format!("Put it before {}", next.title),
            None if list.is_empty() => "Put it last".to_string(),
            None => format!("Put it last in {list}"),
        };
        rsx! {
            button {
                r#type: "button",
                class: "place",
                aria_label: name,
                onclick: move |_| app.move_to(id.clone(), episode.clone(), before.clone()),
                "Put it here"
            }
        }
    };
    rsx! {
        {place(0)}
        for (index , row) in scenes.iter().enumerate() {
            div { class: "scenes-row", "data-moving": row.id == moving,
                span { class: "scenes-number", if row.episode != UNPLACED { "{row.number}" } }
                span { "{row.title}" }
            }
            {place(index + 1)}
        }
    }
}

/// A scene on the page, or an episode that has none.
struct Section {
    key: String,
    episode: String,
    /// The episode that starts here, and whether it has no scenes.
    begins: Option<(Episode, bool)>,
    row: Option<Row>,
}

#[component]
fn Script() -> Element {
    let app = use_context::<App>();
    let Outline(rows) = use_context();
    let view = app.view.read().clone();
    let form = app.form.read().clone();
    let episodes = app.episodes.read();
    // One flat list: a scene that moves to another episode keeps its place to type
    let mut sections = Vec::new();
    for (episode, scenes) in by_episode(app, &rows.read()) {
        if scenes.is_empty() && episode.id != UNPLACED {
            sections.push(Section {
                key: format!("episode {}", episode.id),
                episode: episode.id.clone(),
                begins: Some((episode, true)),
                row: None,
            });
            continue;
        }
        let mut begins = (!episode.id.is_empty()).then(|| (episode.clone(), false));
        for row in scenes {
            sections.push(Section {
                key: row.id.clone(),
                episode: episode.id.clone(),
                begins: begins.take(),
                row: Some(row),
            });
        }
    }
    rsx! {
        main { class: "paper",
            for Section { key , episode , begins , row } in sections {
                section {
                    key: "{key}",
                    class: "scene-part",
                    hidden: !in_view(&episodes, &view, &episode),
                    if let Some((episode, empty)) = begins {
                        EpisodeTitle {
                            renaming: form == Some(Form::RenameEpisode(episode.id.clone())),
                            episode,
                            empty,
                        }
                    }
                    if let Some(row) = row {
                    SceneLabel { row: row.clone(), renaming: form == Some(Form::Rename(row.id.clone())) }
                    if row.spare && !row.conflict {
                        Versions { id: row.id.clone() }
                    }
                    if row.conflict {
                        Conflict { id: row.id.clone() }
                    }
                    div {
                        class: "scene-text",
                        "data-scene": "{row.id}",
                        contenteditable: "true",
                        spellcheck: "true",
                        autocapitalize: "sentences",
                        role: "textbox",
                        aria_multiline: "true",
                        aria_label: "{row.title}",
                    }
                    if form == Some(Form::AddAfter(row.id.clone())) {
                        NewScene { after: row.id.clone() }
                    }
                    }
                }
            }
        }
    }
}

#[component]
fn EpisodeTitle(episode: Episode, empty: bool, renaming: bool) -> Element {
    let app = use_context::<App>();
    let (mut form, mut moving) = (app.form, app.moving);
    if episode.id == UNPLACED {
        return rsx! {
            h2 { class: "episode-title", "{episode.title}" }
            p { class: "scene-label", "The page count and the PDF of the script leave these out until they have a place." }
        };
    }
    let [to_rename, to_move, to_fill, to_delete] = [(); 4].map(|()| episode.id.clone());
    rsx! {
        h2 { class: "episode-title", "{episode.full_name()}" }
        if renaming {
            form {
                class: "scene-form",
                onsubmit: move |event| {
                    event.prevent_default();
                    app.rename_episode(to_rename.clone(), typed(&event, "title"));
                },
                label {
                    "Title of the episode"
                    input { name: "title", initial_value: "{episode.title}", onmounted: focus }
                }
                button { r#type: "submit", "Save title" }
                button { r#type: "button", onclick: move |_| form.set(None), "Cancel" }
            }
        } else {
            div { class: "scene-label episode-label",
                span {
                    if episode.number.is_none() {
                        "This episode has no place in the series yet."
                    }
                }
                div { class: "scene-actions",
                    button { r#type: "button", onclick: move |_| form.set(Some(Form::RenameEpisode(to_rename.clone()))), "Rename episode" }
                    button { r#type: "button", onclick: move |_| moving.set(Some(Moving::Episode(to_move.clone()))), "Move episode" }
                    if empty {
                        button { r#type: "button", onclick: move |_| app.add_first(to_fill.clone()), "Add a scene" }
                        button { r#type: "button", onclick: move |_| app.delete_episode(to_delete.clone()), "Delete episode" }
                    }
                }
            }
        }
    }
}

#[component]
fn SceneLabel(row: Row, renaming: bool) -> Element {
    let app = use_context::<App>();
    let (mut form, mut moving) = (app.form, app.moving);
    if renaming {
        return rsx! { Rename { row } };
    }
    let [to_note, to_rename, to_move, to_add, to_delete] = [(); 5].map(|()| row.id.clone());
    let to_read = row.id.clone();
    rsx! {
        div { class: "scene-label",
            div {
                // The typing area hears the right-click or the long press on it
                span { class: "scene-title", "data-title": "{row.id}", title: "Right-click for a note on this scene", "{row.label()}" }
                if row.notes > 0 {
                    button { r#type: "button", class: "scene-notes", title: "Read them, or write another one", onclick: move |_| app.open_notes(to_read.clone(), None), "{how_many(row.notes)}" }
                }
            }
            div { class: "scene-actions",
                if row.notes == 0 {
                    button { r#type: "button", onclick: move |_| app.open_notes(to_note.clone(), None), "Note" }
                }
                button { r#type: "button", onclick: move |_| form.set(Some(Form::Rename(to_rename.clone()))), "Rename" }
                button { r#type: "button", onclick: move |_| moving.set(Some(Moving::Scene(to_move.clone()))), "Move" }
                button { r#type: "button", onclick: move |_| form.set(Some(Form::AddAfter(to_add.clone()))), "Add scene after" }
                button { r#type: "button", onclick: move |_| app.delete(to_delete.clone()), "Delete" }
            }
        }
    }
}

/// What was typed in a box of a form. The boxes keep their own text until then: sending each
/// letter to Rust and back loses some when typing fast.
pub fn typed(event: &Event<FormData>, name: &str) -> String {
    match event.get_first(name) {
        Some(FormValue::Text(text)) => text,
        _ => String::new(),
    }
}

/// Puts the keyboard in a form that just appeared.
pub fn focus(event: Event<MountedData>) {
    spawn(async move {
        let _ = event.set_focus(true).await;
    });
}

/// Scrolls just far enough to see all of a form that just appeared.
pub fn show(_: Event<MountedData>) {
    spawn(async move {
        // After the first box of the form got the keyboard, which scrolls too
        tokio::time::sleep(std::time::Duration::from_millis(60)).await;
        // Dioxus scrolls to the top of it, whatever it is asked
        document::eval(
            "[...document.querySelectorAll('.mark-form')].at(-1)?.scrollIntoView({ block: 'nearest' })",
        );
    });
}

#[component]
fn Rename(row: Row) -> Element {
    let app = use_context::<App>();
    let mut form = app.form;
    let id = row.id.clone();
    rsx! {
        form {
            class: "scene-form",
            onsubmit: move |event| {
                event.prevent_default();
                app.rename(id.clone(), typed(&event, "title"));
            },
            label {
                "Title"
                input { name: "title", initial_value: "{row.title}", onmounted: focus }
            }
            button { r#type: "submit", "Rename" }
            button { r#type: "button", onclick: move |_| form.set(None), "Cancel" }
        }
    }
}

#[component]
fn NewScene(after: String) -> Element {
    let app = use_context::<App>();
    let mut form = app.form;
    rsx! {
        form {
            class: "scene-form scene-new",
            onsubmit: move |event| {
                event.prevent_default();
                app.add_scene(Some(after.clone()), typed(&event, "title"), typed(&event, "heading"));
            },
            label {
                "Title"
                input { name: "title", onmounted: focus }
            }
            label {
                "Heading"
                input { name: "heading", placeholder: "INT. PLACE - DAY" }
            }
            button { r#type: "submit", "Add scene" }
            button { r#type: "button", onclick: move |_| form.set(None), "Cancel" }
        }
    }
}

#[component]
fn Versions(id: String) -> Element {
    let app = use_context::<App>();
    let (this, other) = (id.clone(), id);
    rsx! {
        div { class: "conflict", role: "alert",
            p { "This scene was changed on two devices before they could sync, so there are two versions. The page shows one of them. Whichever you choose, the other stays in .backups/versions." }
            button { r#type: "button", onclick: move |_| app.choose(this.clone(), false), "Keep the one on the page" }
            button { r#type: "button", onclick: move |_| app.choose(other.clone(), true), "Use the other one" }
        }
    }
}

#[component]
fn Conflict(id: String) -> Element {
    let app = use_context::<App>();
    let (mine, other) = (id.clone(), id);
    rsx! {
        div { class: "conflict", role: "alert",
            p { "This scene was also changed somewhere else, so your version isn't saved yet." }
            button { r#type: "button", onclick: move |_| app.settle(mine.clone(), true), "Keep what's in this window" }
            button { r#type: "button", onclick: move |_| app.settle(other.clone(), false), "Use the other version" }
        }
    }
}

/* ── Beside the page ── */

const TABS: [(Tab, &str, &str); 3] = [
    (
        Tab::Scene,
        "Scene",
        "Who speaks in the scene, and its threads",
    ),
    (
        Tab::Quotes,
        "Quotes",
        "What is written down about how someone talks",
    ),
    (Tab::Lines, "Lines", "Everything someone says in the script"),
];

/// The panel beside the page. On a phone it opens over the script.
#[component]
fn Beside() -> Element {
    let app = use_context::<App>();
    let now = *app.tab.read();
    rsx! {
        aside { class: "beside", "data-open": app.drawer.read().as_ref() == Some(&Drawer::Beside), aria_label: "Beside the script",
            div { class: "beside-top",
                div { role: "group", aria_label: "What the panel shows",
                    for (value , name , title) in TABS {
                        button { r#type: "button", title, aria_pressed: now == value, onclick: move |_| app.show_tab(value), "{name}" }
                    }
                    button { r#type: "button", class: "on-phone", onclick: move |_| app.close_drawer(), "Close" }
                }
                if now != Tab::Scene {
                    Whose {}
                }
            }
            if now == Tab::Scene {
                ThisScene {}
            } else {
                Voices { tab: now }
            }
        }
    }
}

/// What there is to know about the place of the cursor.
#[component]
fn ThisScene() -> Element {
    let app = use_context::<App>();
    let insight = use_memo(move || app.insight());
    let insight = insight.read();
    let name = insight.speaker.as_ref().map(|speaker| speaker.name.clone());
    let others = insight
        .voices
        .iter()
        .filter(|(other, _)| Some(other) != name.as_ref());
    let others: Vec<_> = others.cloned().collect();
    let cast = insight.cast.clone();
    let file_of = move |name: &String| {
        let known = cast.iter().find(|(other, _)| other == name);
        known.and_then(|(_, file)| file.clone())
    };
    let mut form = app.marking;
    let here = app.at.read().as_ref().map(|at| at.id.clone());
    let scene = here.clone();
    let marking = form
        .read()
        .clone()
        .filter(|marking| marking.thread.is_none() && Some(&marking.scene) == here.as_ref());
    let open: Vec<String> = insight
        .waiting
        .iter()
        .map(|thread| thread.id.clone())
        .collect();
    rsx! {
        div { class: "beside-scene",
            if let Some(speaker) = insight.speaker.clone() {
                About { speaker }
            }
            if !others.is_empty() {
                h2 { if name.is_some() { "Others in this scene" } else { "Lines in this scene" } }
                dl {
                    for (name , lines) in others {
                        dt { key: "{name}",
                            Person { name: name.clone(), file: file_of(&name) }
                        }
                        dd { "{lines}" }
                    }
                }
            }
            if let Some(scene) = scene {
                h2 { "Threads in this scene" }
                for thread in insight.threads.iter() {
                    ThreadNote { key: "{thread.id}", thread: thread.clone(), scene: scene.clone() }
                }
                if let Some(marking) = marking {
                    MarkForm { key: "{marking.form()}", marking, speaker: insight.speaker.clone(), open }
                } else {
                    button {
                        r#type: "button",
                        class: "mark",
                        onclick: move |_| form.set(Some(Marking { scene: scene.clone(), thread: None, was: None })),
                        "Add a thread"
                    }
                }
            }
            if let (Some(name), false) = (name, insight.waiting.is_empty()) {
                h2 { "Other open threads for {name}" }
                for thread in insight.waiting.iter() {
                    ThreadNote { key: "{thread.id}", thread: thread.clone(), scene: here.clone().unwrap_or_default() }
                }
            }
            for file in app.notes.read().spares.iter() {
                p { class: "beside-problem", "{file} is a second version from another device. It isn't counted here." }
            }
            for file in app.notes.read().problems.iter() {
                p { class: "beside-problem", "{file} can't be read, so it isn't counted here." }
            }
        }
    }
}

/// The name of someone who speaks. It opens their profile.
#[component]
fn Person(name: String, file: Option<String>) -> Element {
    let app = use_context::<App>();
    let title = if file.is_some() {
        "Open their profile"
    } else {
        "Make a profile"
    };
    let cue = name.clone();
    rsx! {
        button { r#type: "button", title, onclick: move |_| app.open_character(&cue, file.clone()), "{name}" }
    }
}

#[component]
fn About(speaker: Speaker) -> Element {
    let app = use_context::<App>();
    let company: Vec<String> = speaker
        .company
        .iter()
        .map(|(name, scenes)| format!("{name}\u{a0}{scenes}"))
        .collect();
    let company = company.join(", ");
    let film = *app.film.read();
    let episodes = app.episodes.read();
    let short = |id: &str| {
        let number = episodes
            .iter()
            .find(|ep| ep.id == id)
            .and_then(|ep| ep.number);
        number.map_or("Unplaced".into(), |number| format!("Ep {number}"))
    };
    rsx! {
        h2 { class: "beside-name",
            Person { name: speaker.name.clone(), file: speaker.file.clone() }
        }
        dl { title: "Each time a character speaks is one line",
            dt { "Lines in this scene" }
            dd { "{speaker.scene}" }
            dt { if film { "Whole script" } else { "Whole series" } " (no. {speaker.rank})" }
            dd { "{speaker.series}" }
        }
        if !film {
            ol { class: "beside-episodes", aria_label: "Lines in each episode",
                for (name , lines , here) in speaker.episodes.iter() {
                    li { key: "{name}", "data-here": *here,
                        span { "{short(name)}" }
                        strong { "{lines}" }
                    }
                }
            }
        }
        p {
            if speaker.before.is_none() && speaker.after.is_none() {
                if speaker.scene == speaker.series {
                    "Speaks only in this scene."
                }
            } else {
                Way { before: speaker.before.clone(), after: speaker.after.clone(), first: "First scene they speak in", last: "last scene they speak in" }
            }
        }
        if !company.is_empty() {
            p { title: "The number of scenes they both speak in", "Most scenes with {company}" }
        }
    }
}

/// The scenes before and after this one, to go to.
#[component]
fn Way(
    before: Option<Place>,
    after: Option<Place>,
    first: &'static str,
    last: &'static str,
) -> Element {
    let app = use_context::<App>();
    let link = move |place: Place| {
        rsx! {
            button { r#type: "button", title: "Go to this scene", onclick: move |_| app.visit(&place.id), "scene {place.number}" }
        }
    };
    rsx! {
        if let Some(place) = before {
            "Before: "
            {link(place)}
        } else {
            "{first}"
        }
        " · "
        if let Some(place) = after {
            "next: "
            {link(place)}
        } else {
            "{last}"
        }
    }
}

/// Says what the scene does to a thread.
#[component]
fn MarkForm(marking: Marking, speaker: Option<Speaker>, open: Vec<String>) -> Element {
    let app = use_context::<App>();
    let notes = app.notes.read();
    let form = marking.form();
    let thread_key = format!("{form}thread");
    let start = use_hook(|| {
        let kept = app.draft(&thread_key);
        let there = |id: &String| id == "new" || notes.threads.iter().any(|t| t.id == *id);
        let start = marking.thread.clone().or(kept.filter(there));
        start.unwrap_or_default()
    });
    let mut chosen = use_signal(|| start.clone());
    let title = |id: &str| {
        let thread = notes.threads.iter().find(|thread| thread.id == id);
        thread
            .map(|thread| thread.title.clone())
            .unwrap_or_default()
    };
    let mut threads: Vec<(String, String)> = notes
        .threads
        .iter()
        .map(|t| (t.id.clone(), t.title.clone()))
        .collect();
    threads.sort_by_key(|(_, title)| title.to_lowercase());
    let (mine, rest): (Vec<_>, Vec<_>) = threads.into_iter().partition(|(id, _)| open.contains(id));
    let new = chosen.read().as_str() == "new";
    let was = marking.was.clone();
    let effect = match &was {
        Some(was) => was.effect,
        None if new => Effect::Opens,
        None => Effect::Advances,
    };
    let effect_key = format!("{form}effect {new}");
    let kept = app.draft(&effect_key);
    let kept = Effect::ALL
        .into_iter()
        .find(|effect| Some(effect.code()) == kept.as_deref());
    let (usual, effect) = (effect, kept.unwrap_or(effect));
    let name = speaker
        .as_ref()
        .map(|speaker| speaker.name.clone())
        .unwrap_or_default();
    let known = marking.thread.clone().map(|id| (title(&id), id));
    let chosen_already = known.is_some();
    let gone = known.zip(was.clone());
    let (own, dropped, removed) = (form.clone(), form.clone(), form.clone());
    let submit = move |event: Event<FormData>| {
        event.prevent_default();
        let title = typed(&event, "title").trim().to_string();
        let mark = match chosen.read().as_str() {
            "" => return,
            "new" if title.is_empty() => return,
            "new" => Mark::New(
                title,
                speaker.as_ref().and_then(|speaker| speaker.file.clone()),
            ),
            id => Mark::Known(id.to_string()),
        };
        let code = typed(&event, "effect");
        let effect = Effect::ALL.into_iter().find(|effect| effect.code() == code);
        let now = Moment {
            scene: marking.scene.clone(),
            effect: effect.unwrap_or(Effect::Advances),
            beat: marking
                .was
                .as_ref()
                .map(|was| was.beat.clone())
                .unwrap_or_default(),
            note: typed(&event, "note")
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        };
        app.mark(mark, marking.was.clone(), now, own.clone());
    };
    rsx! {
        form { class: "mark-form", onsubmit: submit, onmounted: show,
            if !chosen_already {
                label {
                    "Thread"
                    select { name: "thread", onmounted: focus, onchange: move |event| { app.keep_draft(&thread_key, event.value(), ""); chosen.set(event.value()) },
                        option { value: "", "Choose one" }
                        option { value: "new", selected: new, "A new thread…" }
                        if !mine.is_empty() {
                            optgroup { label: "Open for {name}",
                                for (id , title) in mine {
                                    option { key: "{id}", value: "{id}", selected: chosen.read().as_str() == id, "{title}" }
                                }
                            }
                        }
                        optgroup { label: "Threads",
                            for (id , title) in rest {
                                option { key: "{id}", value: "{id}", selected: chosen.read().as_str() == id, "{title}" }
                            }
                        }
                    }
                }
            }
            if new {
                Kept { form: form.clone(), name: "title", label: "Name of the new thread", first: true }
            }
            label {
                "In this scene it"
                select { key: "{new}", name: "effect", onmounted: move |event| if chosen_already { focus(event) },
                    onchange: move |event| app.keep_draft(&effect_key, event.value(), usual.code()),
                    for option in Effect::ALL {
                        option { value: option.code(), selected: option == effect, "{option.name()}" }
                    }
                }
            }
            Kept { form: form.clone(), name: "note", label: "Note (optional)", long: true, rows: 3, known: was.map(|was| was.note).unwrap_or_default() }
            div {
                button { r#type: "submit", if gone.is_some() { "Save" } else { "Add" } }
                button { r#type: "button", onclick: move |_| { app.drop_drafts(&dropped); app.stop_marking() }, "Cancel" }
                if let Some(((title , id) , was)) = gone {
                    button { r#type: "button", class: "mark-remove", onclick: move |_| app.remove_mark(id.clone(), title.clone(), was.clone(), removed.clone()), "Remove" }
                }
            }
        }
    }
}

#[component]
fn ThreadNote(thread: ThreadHere, scene: String) -> Element {
    let mut form = use_context::<App>().marking;
    let marking = form
        .read()
        .clone()
        .filter(|marking| marking.thread.as_ref() == Some(&thread.id) && marking.scene == scene);
    let changing = marking.as_ref().and_then(|marking| marking.was.clone());
    let adding = marking.clone().filter(|marking| marking.was.is_none());
    let id = thread.id.clone();
    let mark = move |was: Option<Moment>| {
        let (scene, thread) = (scene.clone(), Some(id.clone()));
        form.set(Some(Marking { scene, thread, was }));
    };
    // A form that was left open when the app closed has to be seen
    let start = use_hook(|| changing.is_some());
    let effects: Vec<&str> = thread.effects.iter().map(|effect| effect.name()).collect();
    let effects = effects.join(", ");
    let last = if thread.closes || !thread.placed {
        "no later scene"
    } else {
        "no later scene, never closed"
    };
    rsx! {
        details { class: "thread", open: start,
            summary {
                "{thread.title}"
                if !effects.is_empty() {
                    span { class: "thread-effect", " {effects}" }
                }
            }
            if !thread.description.is_empty() {
                p { "{thread.description}" }
            }
            for moment in thread.moments.iter().cloned() {
                if let Some(marking) = marking.clone().filter(|_| changing.as_ref() == Some(&moment)) {
                    MarkForm { key: "{marking.form()}", marking, speaker: None, open: Vec::new() }
                } else {
                p {
                    strong {
                        if moment.beat.is_empty() { "{moment.effect.name()}" } else { "{moment.beat} ({moment.effect.name()})" }
                    }
                    if !moment.note.is_empty() {
                        ": {moment.note}"
                    }
                    " "
                    button { r#type: "button", onclick: { let mut mark = mark.clone(); move |_| mark(Some(moment.clone())) }, "Change" }
                }
                }
            }
            if !thread.payoff.is_empty() {
                p {
                    strong { "Payoff" }
                    ": {thread.payoff}"
                }
            }
            if !thread.notes.is_empty() {
                p {
                    strong { "Notes" }
                    ": {thread.notes}"
                }
            }
        }
        p { class: "thread-way",
            // Nothing comes before or after a scene without a place
            if thread.placed || thread.before.is_some() || thread.after.is_some() {
                Way { before: thread.before.clone(), after: thread.after.clone(), first: "Starts here", last }
            }
            if thread.moments.is_empty() && adding.is_none() {
                " · "
                button { r#type: "button", onclick: { let mut mark = mark.clone(); move |_| mark(None) }, "add to this scene" }
            }
        }
        if let Some(marking) = adding {
            MarkForm { key: "{marking.form()}", marking, speaker: None, open: Vec::new() }
        }
    }
}

#[component]
fn Message() -> Element {
    let app = use_context::<App>();
    let mut notice = app.notice;
    let Some(shown) = notice() else {
        return rsx! {};
    };
    rsx! {
        div { class: "notice", role: "status",
            span { "{shown.text}" }
            if let Some(undo) = shown.undo {
                button { r#type: "button", onclick: move |_| app.undo(undo.clone()), "Undo" }
            }
            button { r#type: "button", onclick: move |_| notice.set(None), "Close" }
        }
    }
}
