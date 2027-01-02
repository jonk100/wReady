//! The search: finds words in the script and its notes, and replaces a name everywhere. It
//! takes the place of the list of scenes; on a phone it opens over the script.

use std::ops::Range;
use std::time::Duration;

use dioxus::prelude::*;
use tokio::time::sleep;

use crate::profiles::Sort;
use crate::search::{self, GROUPS, Hit, Mention, Rename, Words};
use crate::state::{App, Drawer, Tab, Topic};
use crate::view::{Outline, focus, typed};

/// More places than this aren't listed or coloured: looking for "e" finds tens of thousands.
const LISTED: usize = 500;
/// A pause in the typing, before looking.
const PAUSE: Duration = Duration::from_millis(120);

fn places(count: usize) -> String {
    match count {
        1 => "1 place".into(),
        count => format!("{count} places"),
    }
}

#[component]
pub fn Finder() -> Element {
    let app = use_context::<App>();
    let open = app.search.read().is_some() && app.moving.read().is_none();
    if open {
        rsx! { Open {} }
    } else {
        rsx! {}
    }
}

#[component]
fn Open() -> Element {
    let app = use_context::<App>();
    let hits = use_memo(move || app.hits());
    let search = use_memo(move || app.search.read().clone());
    use_effect(move || {
        let now = search.read().as_ref().and_then(|search| search.now);
        let hits = hits.read();
        app.show_hits(&hits[..hits.len().min(LISTED)], now);
    });
    // The place that was gone to stays in sight in the list
    let now = use_memo(move || search.read().as_ref().and_then(|search| search.now));
    use_effect(move || {
        let _ = now.read();
        document::eval(
            "requestAnimationFrame(() => document.querySelector('.finder [aria-current]')?.scrollIntoView({ block: 'nearest' }))",
        );
    });
    let Some(search) = search.read().clone() else {
        return rsx! {};
    };
    let hits = hits.read();
    let drawer = *app.drawer.read();
    rsx! {
        nav { class: "scenes finder", "data-open": drawer == Some(Drawer::Search), aria_label: "Search",
            div { class: "finder-top",
                div { class: "finder-title",
                    strong { "Search" }
                    button { r#type: "button", onclick: move |_| app.close_search(), "Close" }
                }
                for opened in [search.opened] {
                    Boxes { key: "{opened}", words: search.words.clone() }
                }
            }
            if search.replacing {
                Replacing { hits: hits.clone() }
            } else if search.wanted().is_some() {
                Found { hits: hits.clone() }
            }
        }
        // On a phone the list covers the script, so this goes from place to place
        if drawer != Some(Drawer::Search) && !hits.is_empty() {
            div { class: "on-phone finder-bar", role: "group", aria_label: "Places found",
                button { r#type: "button", onclick: move |_| app.step(true), "Previous" }
                button { r#type: "button", onclick: move |_| app.step(false), "Next" }
                button { r#type: "button", class: "finder-list", onclick: move |_| { let mut drawer = app.drawer; drawer.set(Some(Drawer::Search)) },
                    if let Some(now) = search.now.filter(|now| *now < hits.len()) {
                        "{now + 1} of {hits.len()}"
                    } else {
                        "{places(hits.len())}"
                    }
                }
                button { r#type: "button", onclick: move |_| app.close_search(), "Done" }
            }
        }
    }
}

/// The boxes with the words, and what to do with them.
#[component]
fn Boxes(words: String) -> Element {
    let app = use_context::<App>();
    let replacing = app.search.read().as_ref().is_some_and(|s| s.replacing);
    // The box keeps its own text, so this is only what is in it at the start
    let new = app.search.peek().as_ref().map(|s| s.new.clone());
    let new = new.unwrap_or_default();
    let mut turn = use_signal(|| 0);
    // Not with every letter: a long list takes a moment to show
    let mut look_soon = move |words: String| {
        let own = turn() + 1;
        turn.set(own);
        spawn(async move {
            sleep(PAUSE).await;
            if *turn.peek() == own {
                app.look_for(words);
            }
        });
    };
    rsx! {
        form {
            class: "mark-form",
            onsubmit: move |event| {
                event.prevent_default();
                app.look_for(typed(&event, "find"));
                app.step(false);
            },
            onkeydown: move |event| {
                if event.key() == Key::Enter && event.modifiers().shift() {
                    event.prevent_default();
                    app.step(true);
                }
            },
            label {
                "Find"
                input {
                    name: "find",
                    initial_value: "{words}",
                    autocomplete: "off",
                    onmounted: move |event| {
                        focus(event);
                        document::eval("requestAnimationFrame(() => document.querySelector('[name=find]')?.select())");
                    },
                    oninput: move |event| look_soon(event.value()),
                }
            }
            if replacing {
                label {
                    "Replace with"
                    input {
                        name: "new",
                        initial_value: "{new}",
                        autocomplete: "off",
                        onmounted: focus,
                        oninput: move |event| app.change_search(|search| search.new = event.value()),
                    }
                }
            }
            div {
                button { r#type: "button", title: "Shift+Enter", onclick: move |_| app.step(true), "Previous" }
                button { r#type: "submit", title: "Enter", "Next" }
                button {
                    r#type: "button",
                    class: "mark-remove",
                    aria_expanded: replacing,
                    onclick: move |_| app.change_search(|search| {
                        search.replacing = !search.replacing;
                        search.new.clear();
                        search.now = None;
                        search.except.clear();
                    }),
                    if replacing { "Cancel" } else { "Replace…" }
                }
            }
        }
    }
}

/// A line with the words marked in it.
#[component]
fn Marked(text: String, at: Range<usize>, #[props(default)] speech: String) -> Element {
    let (before, words, after) = search::around(&text, &at);
    rsx! {
        span { class: "finder-line",
            "{before}"
            mark { "{words}" }
            "{after}"
            if !speech.is_empty() {
                span { class: "finder-speech", " {speech}" }
            }
        }
    }
}

/// The places under the scenes they are in, each drawn by `one`.
fn by_scene(app: App, hits: &[Hit], one: impl Fn(usize, &Hit) -> Element) -> Element {
    let Outline(rows) = use_context();
    let rows = rows.read();
    let replacing = app.search.read().as_ref().is_some_and(|s| s.replacing);
    let more = match replacing {
        true => format!("The first {LISTED} are listed. The others change too."),
        false => format!("The first {LISTED} are listed."),
    };
    let listed = &hits[..hits.len().min(LISTED)];
    let mut index = 0;
    let scenes = listed.chunk_by(|a, b| a.place.scene == b.place.scene);
    let scenes = scenes.map(|own| {
        let first = index;
        index += own.len();
        let scene = &own[0].place.scene;
        let row = rows.iter().find(|row| row.id == *scene);
        let label = row.map(|row| row.label()).unwrap_or_default();
        let film = *app.film.read();
        let episodes = app.episodes.read();
        let episode = row.and_then(|row| episodes.iter().find(|ep| ep.id == row.episode));
        let episode = episode.filter(|_| !film).map(|episode| episode.name());
        rsx! {
            div { key: "{scene}",
                h2 {
                    "{label}"
                    if let Some(episode) = episode {
                        small { " · {episode}" }
                    }
                }
                for (at , hit) in own.iter().enumerate() {
                    {one(first + at, hit)}
                }
            }
        }
    });
    rsx! {
        {scenes}
        if hits.len() > LISTED {
            p { "{more}" }
        }
    }
}

fn how_many(hits: &[Hit]) -> String {
    let scenes = hits.chunk_by(|a, b| a.place.scene == b.place.scene).count();
    match (hits.len(), scenes) {
        (0, _) => "Not in the script.".into(),
        (count, 1) => format!("{} in 1 scene", places(count)),
        (count, scenes) => format!("{} in {scenes} scenes", places(count)),
    }
}

/// What was found in the script, and under it what is written down.
#[component]
fn Found(hits: Vec<Hit>) -> Element {
    let app = use_context::<App>();
    let now = app.search.read().as_ref().and_then(|search| search.now);
    let mentions = use_memo(move || {
        let search = app.search.read();
        let words = search.as_ref().and_then(|search| search.wanted());
        let Some(words) = words else {
            return Vec::new();
        };
        let texts = app.texts.read();
        let seen = texts.iter().filter(|text| {
            let kinds = ["characters", "locations", "threads", "ideas", "notes"];
            kinds.contains(&text.kind)
        });
        seen.filter_map(|text| search::in_text(&words, text))
            .collect::<Vec<Mention>>()
    });
    let mentions = mentions.read();
    rsx! {
        p { role: "status", "{how_many(&hits)}" }
        {by_scene(app, &hits, |index, hit| {
            let (text, at, speech) = (hit.text.clone(), hit.at.clone(), hit.speech.clone());
            let hit = hit.clone();
            rsx! {
                button {
                    key: "{index}",
                    r#type: "button",
                    class: "finder-one",
                    aria_current: (now == Some(index)).then_some("true"),
                    onclick: move |_| app.show_hit(index, &hit, false),
                    Marked { text, at, speech }
                }
            }
        })}
        for (name , kinds) in GROUPS {
            if mentions.iter().any(|mention| kinds.contains(&mention.kind)) {
                div { key: "{name}",
                    h2 { "{name}" }
                    for mention in mentions.iter().filter(|mention| kinds.contains(&mention.kind)) {
                        Mentioned { key: "{mention.id}", mention: mention.clone() }
                    }
                }
            }
        }
    }
}

/// Something written down with the words in it, to open.
#[component]
fn Mentioned(mention: Mention) -> Element {
    let app = use_context::<App>();
    let Outline(rows) = use_context();
    let notes = app.notes.read();
    let Mention {
        kind,
        id,
        line,
        at,
        count,
    } = mention;
    let sort = Sort::ALL.into_iter().find(|sort| sort.folder() == kind);
    let thread = notes.threads.iter().find(|thread| thread.id == id);
    let on = notes.on_scenes.iter().find(|note| note.id == id);
    let scene = on.and_then(|note| note.scene.clone());
    let title = match kind {
        "threads" => thread.map(|thread| thread.title.clone()),
        "notes" => {
            let rows = rows.read();
            let row = rows.iter().find(|row| Some(&row.id) == scene.as_ref());
            row.map(|row| row.label())
        }
        "ideas" => None,
        _ => {
            let mut profiles = notes.profiles.iter();
            let own = profiles.find(|own| Some(own.sort) == sort && own.id == id);
            own.map(|own| own.name.clone())
        }
    };
    // A thread is in the panel beside the first scene it is in
    let first = thread.and_then(|thread| thread.scenes.first());
    let first = first.map(|moment| moment.scene.clone());
    let open = move |_| {
        let topic = match (sort, &scene) {
            (Some(sort), _) => Topic::Profiles(sort),
            (_, Some(scene)) => Topic::Scene {
                scene: scene.clone(),
            },
            _ if kind == "ideas" => Topic::Ideas,
            _ => {
                if let Some(first) = &first {
                    app.visit(first);
                    app.show_tab(Tab::Scene);
                }
                return;
            }
        };
        app.show_topic(topic);
        app.open_profile(Some(id.clone()));
    };
    rsx! {
        button { r#type: "button", class: "finder-one", onclick: open,
            if let Some(title) = title {
                strong { "{title}" }
            }
            Marked { text: line, at }
            if count > 1 {
                small { "{places(count)}" }
            }
        }
    }
}

/// Every place that gets the new words, with a tick to take away.
#[component]
fn Replacing(hits: Vec<Hit>) -> Element {
    let app = use_context::<App>();
    let search = app.search.read().clone();
    let old = use_memo(move || {
        let search = app.search.read();
        search.as_ref().map(|s| s.words.trim().to_string())
    });
    let new = use_memo(move || {
        let search = app.search.read();
        search.as_ref().map(|s| s.new.trim().to_string())
    });
    // How many places each group of files has, and in how many files
    let groups = use_memo(move || {
        let old = old.read().clone().unwrap_or_default();
        let Some(rename) = Rename::new(&old, &old) else {
            return Vec::new();
        };
        let texts = app.texts.read();
        let count = |kinds: &[&str]| {
            let own = texts.iter().filter(|text| kinds.contains(&text.kind));
            let counts = own.map(|text| rename.in_file(text.kind, &text.raw).1);
            let counts: Vec<usize> = counts.filter(|count| *count > 0).collect();
            (counts.iter().sum::<usize>(), counts.len())
        };
        let all = GROUPS.iter().map(|(name, kinds)| (*name, count(kinds)));
        all.filter(|(_, (places, _))| *places > 0)
            .collect::<Vec<_>>()
    });
    // The same words with other capitals, which stay as they are
    let others = use_memo(move || {
        let old = old.read().clone().unwrap_or_default();
        let (Some(any), Some(exact)) = (Words::whole(&old), Words::exactly(&old)) else {
            return Vec::new();
        };
        let mut ways: Vec<String> = Vec::new();
        for hit in app.places_of(&any) {
            let way = &hit.text[hit.at];
            if ways.len() < 3 && exact.find(way).is_empty() && !ways.iter().any(|w| w == way) {
                ways.push(way.to_string());
            }
        }
        ways
    });
    let taken = use_memo(move || {
        let new = new.read().clone().unwrap_or_default();
        Words::exactly(&new).map_or(0, |words| app.places_of(&words).len())
    });
    let Some(search) = search else {
        return rsx! {};
    };
    let (old, new) = (search.words.trim(), search.new.trim());
    if old.is_empty() {
        return rsx! {};
    }
    let kept = |hit: &&Hit| !search.except.contains(&hit.place);
    let groups = groups.read();
    let elsewhere = groups
        .iter()
        .filter(|(name, _)| !search.except_groups.contains(name));
    let count =
        hits.iter().filter(kept).count() + elsewhere.map(|(_, (places, _))| places).sum::<usize>();
    let what = if count == 1 { "place" } else { "places" };
    rsx! {
        p { "Only whole words with the same capitals, or all in capitals." }
        if !others.read().is_empty() {
            p { "So this stays as it is:" }
            div { class: "finder-others",
                for other in others.read().iter().cloned() {
                    button {
                        key: "{other}",
                        r#type: "button",
                        onclick: {
                            let other = other.clone();
                            move |_| {
                                app.look_for(other.clone());
                                app.change_search(|search| search.opened += 1);
                            }
                        },
                        "Replace “{other}” instead"
                    }
                }
            }
        }
        if taken() > 0 && new != old {
            p { class: "beside-problem", "“{new}” is already in the script, in {places(taken())}. Once they are the same you can't tell them apart." }
        }
        button {
            r#type: "button",
            class: "finder-replace",
            disabled: search.busy || count == 0 || new.is_empty() || new == old,
            onclick: move |_| app.replace(),
            "Replace in {count} {what}"
        }
        if !groups.is_empty() {
            h2 { "In your notes" }
            for (name , (found , files)) in groups.iter().copied() {
                label { key: "{name}", class: "finder-tick",
                    input {
                        r#type: "checkbox",
                        checked: !search.except_groups.contains(&name),
                        onchange: move |event| app.change_search(|search| {
                            search.except_groups.retain(|other| *other != name);
                            if !event.checked() {
                                search.except_groups.push(name);
                            }
                        }),
                    }
                    span {
                        "{name}"
                        small { if files == 1 { "{places(found)} in 1 file" } else { "{places(found)} in {files} files" } }
                    }
                }
            }
        }
        h2 { "In the script" }
        p { "{how_many(&hits)}" }
        {by_scene(app, &hits, |index, hit| {
            let (text, at, speech) = (hit.text.clone(), hit.at.clone(), hit.speech.clone());
            let place = hit.place.clone();
            rsx! {
                label {
                    key: "{index}",
                    class: "finder-tick",
                    aria_current: (search.now == Some(index)).then_some("true"),
                    input {
                        r#type: "checkbox",
                        checked: !search.except.contains(&place),
                        onchange: move |event| app.change_search(|search| {
                            search.except.retain(|other| *other != place);
                            if !event.checked() {
                                search.except.push(place.clone());
                            }
                        }),
                    }
                    Marked { text, at, speech }
                }
            }
        })}
    }
}
