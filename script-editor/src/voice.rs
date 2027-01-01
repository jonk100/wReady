//! The tabs of the panel beside the page about how someone talks: what is written down about
//! it, and everything they say in the script.

use dioxus::prelude::*;

use crate::blocks::Kind;
use crate::insight::Speech;
use crate::profiles::{self, Profile, Sort};
use crate::shelf::Shown;
use crate::state::{Adding, App, Tab};
use crate::view::Outline;

/// Who the tabs are about. It follows the cursor until someone is chosen.
#[component]
pub fn Whose() -> Element {
    let app = use_context::<App>();
    let scene = use_memo(move || app.insight().voices);
    let everyone = use_memo(move || app.everyone());
    let here: Vec<String> = scene.read().iter().map(|(name, _)| name.clone()).collect();
    let others = everyone.read();
    let others: Vec<&String> = others.iter().filter(|name| !here.contains(name)).collect();
    let chosen = app.whose.read().clone();
    let choose = move |event: Event<FormData>| {
        app.choose_whose(Some(event.value()).filter(|name| !name.is_empty()));
    };
    let choice = |name: &String| {
        rsx! {
            option { key: "{name}", value: "{name}", selected: chosen.as_ref() == Some(name), "{name}" }
        }
    };
    rsx! {
        label { class: "beside-whose",
            "Whose"
            select { onchange: choose,
                option { value: "", selected: chosen.is_none(), "Whoever is speaking" }
                if !here.is_empty() {
                    optgroup { label: "In this scene",
                        for name in here.iter() {
                            {choice(name)}
                        }
                    }
                }
                if !others.is_empty() {
                    optgroup { label: "Everyone else",
                        for name in others {
                            {choice(name)}
                        }
                    }
                }
            }
        }
    }
}

/// The quotes or the lines of whoever is chosen or is speaking.
#[component]
pub fn Voices(tab: Tab) -> Element {
    let app = use_context::<App>();
    let name = use_memo(move || {
        let chosen = app.whose.read().clone();
        chosen.or_else(|| app.insight().speaker.map(|speaker| speaker.name))
    });
    let Some(name) = name.read().clone() else {
        return rsx! {
            p { "Put the cursor in what someone says, or choose someone above." }
        };
    };
    if tab == Tab::Quotes {
        rsx! { Quotes { name } }
    } else {
        rsx! { Lines { name } }
    }
}

#[component]
fn Quotes(name: ReadSignal<String>) -> Element {
    let app = use_context::<App>();
    let people = use_memo(move || app.voice(&name.read()).people);
    use_effect(move || {
        let _ = people.read();
        app.panel_top();
    });
    let people = people.read();
    rsx! {
        for (name , file) in people.iter() {
            QuotesOf { key: "{name}", name: name.clone(), file: file.clone() }
        }
    }
}

#[component]
fn QuotesOf(name: String, file: Option<String>) -> Element {
    let app = use_context::<App>();
    let notes = app.notes.read();
    let profile: Option<&Profile> = notes
        .profiles
        .iter()
        .find(|p| p.sort == Sort::Character && Some(&p.id) == file.as_ref());
    let sections = profile.map(Profile::voice).unwrap_or_default();
    let (cue, known) = (name.clone(), profile.is_some());
    let add = move |_| {
        app.open_character(&cue, file.clone());
        if known {
            app.add(Some(Adding::Quote));
        }
    };
    rsx! {
        h2 { class: "beside-name", "{name}" }
        if !known {
            p { "There is no profile of {name} yet, to keep quotes in." }
        } else if sections.is_empty() {
            p { "Nothing is written down about how {name} talks yet." }
        }
        for section in sections {
            div { key: "{section.title}", class: "quotes",
                h2 { "{section.title}" }
                for (at , piece) in profiles::pieces(&section.text).into_iter().enumerate() {
                    Shown { key: "{at}", piece }
                }
            }
        }
        button { r#type: "button", class: "mark", onclick: add, if known { "Add a quote" } else { "Make a profile" } }
    }
}

#[component]
fn Lines(name: ReadSignal<String>) -> Element {
    let app = use_context::<App>();
    let Outline(rows) = use_context();
    let voice = use_memo(move || app.voice(&name.read()));
    let near = use_memo(move || voice.read().near.clone());
    // The speech at the cursor stays in sight, also when the panel opens over the script
    use_effect(move || {
        let _ = (near.read(), app.drawer.read());
        document::eval(
            "requestAnimationFrame(() => {
                const speech = document.querySelector('.speech[data-near]');
                const panel = speech?.closest('.beside');
                if (!panel) return;
                const top = panel.querySelector('.beside-top').getBoundingClientRect().bottom;
                const [all, own] = [panel.getBoundingClientRect(), speech.getBoundingClientRect()];
                if (own.top < top || own.bottom > all.bottom) panel.scrollTop += own.top - top - (all.bottom - top) / 4;
            })",
        );
    });
    let voice = voice.read();
    let rows = rows.read();
    let scenes = voice.scenes.iter().filter_map(|(id, speeches)| {
        let row = rows.iter().find(|row| row.id == *id)?;
        Some((row, speeches))
    });
    rsx! {
        h2 { class: "beside-name", "{name}" }
        if voice.scenes.is_empty() {
            p { "{name} doesn't say anything in the script yet." }
        }
        for (row , speeches) in scenes {
            div { key: "{row.id}",
                h2 {
                    button { r#type: "button", title: "Go to this scene", onclick: { let id = row.id.clone(); move |_| app.visit(&id) }, "{row.label()}" }
                }
                for speech in speeches {
                    Said {
                        key: "{speech.line}",
                        scene: row.id.clone(),
                        near: voice.near.as_ref().is_some_and(|(scene, line)| *scene == row.id && *line == speech.line),
                        speech: speech.clone(),
                    }
                }
            }
        }
    }
}

/// One speech, to go to.
#[component]
fn Said(scene: String, speech: Speech, near: bool) -> Element {
    let app = use_context::<App>();
    let line = speech.line;
    rsx! {
        button {
            r#type: "button",
            class: "speech",
            title: "Go to these words",
            "data-near": near.then_some("true"),
            aria_current: speech.here.then_some("true"),
            onclick: move |_| app.visit_line(&scene, line),
            for (kind , text) in speech.words {
                if kind == Kind::Parenthetical {
                    em { "{text} " }
                } else {
                    "{text} "
                }
            }
        }
    }
}
