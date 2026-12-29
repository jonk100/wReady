//! What the window looks like: the bar, the list of scenes, and the script on its page.

use dioxus::prelude::*;

use crate::blocks::Kind;
use crate::insight::{Place, Speaker, ThreadHere};
use crate::state::{App, Form, Health, Row, episode_name};

const KINDS: [(Kind, &str, &str); 6] = [
    (Kind::Scene, "scene", "Scene"),
    (Kind::Action, "action", "Action"),
    (Kind::Character, "character", "Character"),
    (Kind::Parenthetical, "parenthetical", "(…)"),
    (Kind::Dialogue, "dialogue", "Dialogue"),
    (Kind::Transition, "transition", "Transition"),
];

/// The outline of the series. Typing doesn't change it, so it doesn't redraw the script.
#[derive(Clone, Copy)]
struct Outline(Memo<Vec<Row>>);

/// The episodes in order, each with its scenes.
fn by_episode(rows: &[Row]) -> Vec<(String, Vec<Row>)> {
    let mut episodes: Vec<(String, Vec<Row>)> = Vec::new();
    for row in rows {
        match episodes.last_mut() {
            Some((episode, scenes)) if *episode == row.episode => scenes.push(row.clone()),
            _ => episodes.push((row.episode.clone(), vec![row.clone()])),
        }
    }
    episodes
}

#[component]
pub fn Root() -> Element {
    let opened = use_hook(|| App::open().map_err(|error| format!("{error:#}")));
    match opened {
        Ok(app) => rsx! { Editor { app: Same(app) } },
        Err(error) => rsx! {
            div { class: "broken",
                h1 { "wReady can't open your script" }
                p { "{error}" }
                p { "It looks for the wReady folder in Projects, in your home folder." }
            }
        },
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
    rsx! {
        Bar {}
        SceneList {}
        Script {}
        Beside {}
        Message {}
    }
}

#[component]
fn Bar() -> Element {
    let app = use_context::<App>();
    let Outline(rows) = use_context();
    let health = use_memo(move || app.health());
    let pages = use_memo(move || app.page_count());
    let kind = use_memo(move || app.at.read().as_ref().map(|at| at.kind));
    let view = app.view.read().clone();
    let mut views: Vec<(String, String)> = by_episode(&rows.read())
        .into_iter()
        .map(|(episode, _)| (episode_name(&episode), episode))
        .collect();
    views.dedup();
    views.push(("All".into(), String::new()));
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
            strong { class: "bar-title", "{app.title}" }
            nav { class: "bar-episodes", aria_label: "Episodes",
                for (name , episode) in views {
                    button {
                        r#type: "button",
                        aria_pressed: episode == view,
                        onclick: move |_| app.show(episode.clone()),
                        "{name}"
                    }
                }
            }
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
            }
            span { class: "bar-pages", title: "Printed pages, without the title page", "{pages}" }
            button { r#type: "button", title: "Save a PDF in Downloads and open it (Ctrl+P)", onclick: move |_| app.pdf(), "PDF" }
            span { class: "bar-status", role: "status", "data-state": state, "{status}" }
        }
    }
}

#[component]
fn SceneList() -> Element {
    let app = use_context::<App>();
    let Outline(rows) = use_context();
    let current = use_memo(move || app.at.read().as_ref().map(|at| at.id.clone()));
    let mut moving = app.moving;
    let view = app.view.read().clone();
    let moved = moving.read().clone();
    let rows = rows.read();
    if let Some(row) = moved.and_then(|id| rows.iter().find(|row| row.id == id)) {
        return rsx! {
            nav { class: "scenes", aria_label: "Where the scene goes",
                p { class: "scenes-moving", "Where should “{row.title}” go?" }
                button { r#type: "button", class: "scenes-cancel", onclick: move |_| moving.set(None), "Cancel" }
                for (episode , scenes) in by_episode(&rows) {
                    h2 { "{episode_name(&episode)}" }
                    Places { episode, scenes, moving: row.id.clone() }
                }
            }
        };
    }
    rsx! {
        nav { class: "scenes", aria_label: "Scenes",
            for (episode , scenes) in by_episode(&rows).into_iter().filter(|(episode, _)| view.is_empty() || *episode == view) {
                if view.is_empty() {
                    h2 { "{episode_name(&episode)}" }
                }
                for row in scenes {
                    button {
                        key: "{row.id}",
                        r#type: "button",
                        "data-link": "{row.id}",
                        aria_current: if current.read().as_ref() == Some(&row.id) { "true" },
                        onclick: move |_| app.go(&row.id),
                        span { class: "scenes-number", "{row.number}" }
                        span { "{row.title}" }
                    }
                }
            }
        }
    }
}

/// The scenes of an episode with the places between them where the moving scene can go.
#[component]
fn Places(episode: String, scenes: Vec<Row>, moving: String) -> Element {
    let app = use_context::<App>();
    let from = scenes.iter().position(|row| row.id == moving);
    let place = |index: usize| {
        // Right before and after itself is where it is now
        if from.is_some_and(|from| index == from || index == from + 1) {
            return rsx! {};
        }
        let (id, episode) = (moving.clone(), episode.clone());
        let before = scenes.get(index).map(|row| row.id.clone());
        rsx! {
            button {
                r#type: "button",
                class: "place",
                onclick: move |_| app.move_to(id.clone(), episode.clone(), before.clone()),
                "Put it here"
            }
        }
    };
    rsx! {
        {place(0)}
        for (index , row) in scenes.iter().enumerate() {
            div { class: "scenes-row", "data-moving": row.id == moving,
                span { class: "scenes-number", "{row.number}" }
                span { "{row.title}" }
            }
            {place(index + 1)}
        }
    }
}

#[component]
fn Script() -> Element {
    let app = use_context::<App>();
    let Outline(rows) = use_context();
    let view = app.view.read().clone();
    let form = app.form.read().clone();
    let rows = rows.read();
    rsx! {
        main { class: "paper",
            for (index , row) in rows.iter().enumerate() {
                section {
                    key: "{row.id}",
                    class: "scene-part",
                    hidden: !view.is_empty() && row.episode != view,
                    if view.is_empty() && (index == 0 || rows[index - 1].episode != row.episode) {
                        h2 { class: "episode-title", "{episode_name(&row.episode)}" }
                    }
                    SceneLabel { row: row.clone(), renaming: form == Some(Form::Rename(row.id.clone())) }
                    if row.conflict {
                        Conflict { id: row.id.clone() }
                    }
                    div {
                        class: "scene-text",
                        "data-scene": "{row.id}",
                        contenteditable: "true",
                        spellcheck: "true",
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

#[component]
fn SceneLabel(row: Row, renaming: bool) -> Element {
    let app = use_context::<App>();
    let (mut form, mut moving) = (app.form, app.moving);
    if renaming {
        return rsx! { Rename { row } };
    }
    let [to_rename, to_move, to_add, to_delete] = [(); 4].map(|()| row.id.clone());
    rsx! {
        div { class: "scene-label",
            span { "{row.number}. {row.title}" }
            div { class: "scene-actions",
                button { r#type: "button", onclick: move |_| form.set(Some(Form::Rename(to_rename.clone()))), "Rename" }
                button { r#type: "button", onclick: move |_| moving.set(Some(to_move.clone())), "Move" }
                button { r#type: "button", onclick: move |_| form.set(Some(Form::AddAfter(to_add.clone()))), "Add scene after" }
                button { r#type: "button", onclick: move |_| app.delete(to_delete.clone()), "Delete" }
            }
        }
    }
}

/// What was typed in a box of a form. The boxes keep their own text until then: sending each
/// letter to Rust and back loses some when typing fast.
fn typed(event: &Event<FormData>, name: &str) -> String {
    match event.get_first(name) {
        Some(FormValue::Text(text)) => text,
        _ => String::new(),
    }
}

/// Puts the keyboard in a form that just appeared.
fn focus(event: Event<MountedData>) {
    spawn(async move {
        let _ = event.set_focus(true).await;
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
                app.add_after(after.clone(), typed(&event, "title"), typed(&event, "heading"));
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

/// What there is to know about the place of the cursor.
#[component]
fn Beside() -> Element {
    let app = use_context::<App>();
    let insight = use_memo(move || app.insight());
    let insight = insight.read();
    let name = insight.speaker.as_ref().map(|speaker| speaker.name.clone());
    let others = insight
        .voices
        .iter()
        .filter(|(other, _)| Some(other) != name.as_ref());
    let others: Vec<_> = others.cloned().collect();
    rsx! {
        aside { class: "beside", aria_label: "About this place in the script",
            if let Some(speaker) = insight.speaker.clone() {
                About { speaker }
            }
            if !others.is_empty() {
                h2 { if name.is_some() { "Others in this scene" } else { "Lines in this scene" } }
                dl {
                    for (name , lines) in others {
                        dt { key: "{name}", "{name}" }
                        dd { "{lines}" }
                    }
                }
            }
            if !insight.threads.is_empty() {
                h2 { "Threads in this scene" }
                for thread in insight.threads.iter() {
                    ThreadNote { key: "{thread.id}", thread: thread.clone() }
                }
            }
            if let (Some(name), false) = (name, insight.waiting.is_empty()) {
                h2 { "Other open threads for {name}" }
                for thread in insight.waiting.iter() {
                    ThreadNote { key: "{thread.id}", thread: thread.clone() }
                }
            }
            for file in app.notes.read().problems.iter() {
                p { class: "beside-problem", "src/content/{file} can't be read, so it isn't counted here." }
            }
        }
    }
}

#[component]
fn About(speaker: Speaker) -> Element {
    let company: Vec<String> = speaker
        .company
        .iter()
        .map(|(name, scenes)| format!("{name}\u{a0}{scenes}"))
        .collect();
    let company = company.join(", ");
    rsx! {
        h2 { class: "beside-name", "{speaker.name}" }
        dl { title: "Each time a character speaks is one line",
            dt { "Lines in this scene" }
            dd { "{speaker.scene}" }
            dt { "Whole series (no. {speaker.rank})" }
            dd { "{speaker.series}" }
        }
        ol { class: "beside-episodes", aria_label: "Lines in each episode",
            for (name , lines , here) in speaker.episodes.iter() {
                li { key: "{name}", "data-here": *here,
                    span { "Ep {name.trim_start_matches(\"episode-\")}" }
                    strong { "{lines}" }
                }
            }
        }
        p {
            if speaker.before.is_none() && speaker.after.is_none() {
                "Speaks only in this scene."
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

#[component]
fn ThreadNote(thread: ThreadHere) -> Element {
    let effects: Vec<&str> = thread.effects.iter().map(|effect| effect.name()).collect();
    let effects = effects.join(", ");
    let last = if thread.closes {
        "no later scene"
    } else {
        "no later scene, never closed"
    };
    rsx! {
        details { class: "thread",
            summary {
                "{thread.title}"
                if !effects.is_empty() {
                    span { class: "thread-effect", " {effects}" }
                }
            }
            if !thread.description.is_empty() {
                p { "{thread.description}" }
            }
            for (beat , note) in thread.beats.iter() {
                p {
                    strong { "{beat}" }
                    if !note.is_empty() {
                        ": {note}"
                    }
                }
            }
            if !thread.payoff.is_empty() {
                p {
                    strong { "Payoff" }
                    ": {thread.payoff}"
                }
            }
        }
        p { class: "thread-way",
            Way { before: thread.before.clone(), after: thread.after.clone(), first: "Starts here", last }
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
