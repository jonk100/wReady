//! The characters and locations of a script: the lists, a profile, and the small forms that
//! add something to it. Ideas are next to them, until they are moved to where they belong.
//! The notes on a scene open in the same place.

use dioxus::prelude::*;

use crate::files::UNPLACED;
use crate::files::{NEW_SCENE, Named, Target};
use crate::insight::{Idea, Spot};
use crate::profiles::{
    self, ACTS, Change, Detail, Input, NOTES, Piece, Profile, Section, Sort, Words,
};
use crate::state::{Adding, App, Done, Goal, Row, Shelf as Open, Topic};
use crate::view::{focus, show, typed};

/// Profiles with less text than this are shown whole.
const SHORT: usize = 1500;

#[component]
pub fn Shelf() -> Element {
    let app = use_context::<App>();
    let Some(shelf) = app.shelf.read().clone() else {
        return rsx! {};
    };
    let notes = app.notes.read();
    // It is gone when making it was undone, or when the other computer deleted it
    let open = notes
        .profiles
        .iter()
        .find(|p| Topic::Profiles(p.sort) == shelf.topic && Some(&p.id) == shelf.open.as_ref());
    let idea = notes
        .written_down(&shelf.topic)
        .find(|idea| Some(&idea.id) == shelf.open.as_ref());
    let one = open.is_some() || idea.is_some();
    let new = match &shelf.adding {
        Some(Adding::Profile(name)) if !one => Some(name.clone()),
        _ => None,
    };
    let inside = one || new.is_some();
    let on_scene = matches!(shelf.topic, Topic::Scene { .. });
    let tabs = Sort::ALL.into_iter().map(Topic::Profiles);
    let tabs: Vec<Topic> = tabs.chain([Topic::Ideas]).collect();
    let label = if on_scene {
        "Notes on a scene"
    } else {
        "Characters, locations and ideas"
    };
    rsx! {
        aside { class: "shelf", "data-open": "true", aria_label: label,
            div { class: "shelf-top",
                if inside {
                    button { r#type: "button", onclick: move |_| app.shelf_back(), if one && shelf.adding.is_some() { "‹ Back" } else { "‹ {plural(&shelf.topic)}" } }
                } else if on_scene {
                    strong { "Notes" }
                } else {
                    for topic in tabs {
                        button {
                            r#type: "button",
                            aria_pressed: topic == shelf.topic,
                            onclick: {
                                let topic = topic.clone();
                                move |_| app.show_topic(topic.clone())
                            },
                            "{plural(&topic)}"
                        }
                    }
                }
                button { r#type: "button", class: "shelf-close", onclick: move |_| app.close_shelf(), "Close" }
            }
            if let Some(profile) = open {
                OneProfile { key: "{profile.id}", profile: profile.clone(), shelf: shelf.clone() }
            } else if let Some(idea) = idea {
                OneIdea { key: "{idea.id}", idea: idea.clone(), adding: shelf.adding.clone() }
            } else if let Topic::Profiles(sort) = shelf.topic {
                if let Some(name) = new {
                    NewProfile { sort, name }
                } else {
                    List { key: "{sort.folder()}", sort }
                }
            } else {
                WrittenDown { key: "{shelf.topic:?}", shelf: shelf.clone() }
            }
        }
    }
}

fn plural(topic: &Topic) -> &'static str {
    match topic {
        Topic::Profiles(sort) => sort.plural(),
        Topic::Scene { .. } => "Notes",
        Topic::Ideas => "Ideas",
    }
}

#[component]
fn List(sort: Sort) -> Element {
    let app = use_context::<App>();
    let cast = use_memo(move || app.insight().cast);
    let cast = match sort {
        Sort::Character => cast(),
        Sort::Location => Vec::new(),
    };
    let notes = app.notes.read();
    let all: Vec<&Profile> = notes.profiles.iter().filter(|p| p.sort == sort).collect();
    let row = |profile: &Profile| {
        let id = profile.id.clone();
        rsx! {
            button { key: "{profile.id}", r#type: "button", class: "shelf-one", onclick: move |_| app.open_profile(Some(id.clone())),
                "{profile.name}"
                if profile.other.is_some() {
                    strong { " · two versions" }
                }
            }
        }
    };
    let here = cast.iter().map(|(name, file)| {
        let known = all.iter().find(|profile| Some(&profile.id) == file.as_ref());
        match known {
            Some(profile) => row(profile),
            None => {
                let cue = name.clone();
                rsx! {
                    button { key: "{name}", r#type: "button", class: "shelf-one", onclick: move |_| app.open_character(&cue, None),
                        "{profiles::as_name(name)}"
                        span { " · no profile yet" }
                    }
                }
            }
        }
    });
    rsx! {
        button { r#type: "button", class: "shelf-new", onclick: move |_| app.add(Some(Adding::Profile(String::new()))), "New {sort.one()}" }
        if !cast.is_empty() {
            h2 { "In this scene" }
            {here}
            h2 { "All characters" }
        }
        for profile in all.iter() {
            {row(profile)}
        }
    }
}

#[component]
fn NewProfile(sort: Sort, name: String) -> Element {
    let app = use_context::<App>();
    let mut error = use_signal(String::new);
    let form = Adding::Profile(name.clone()).form(&Topic::Profiles(sort), &app.project.read());
    let drafts = form.clone();
    let notes = app.notes.read();
    // The folders the script sorts its profiles in, if it does
    let own = notes.profiles.iter().filter(|p| p.sort == sort);
    let mut groups: Vec<String> = own
        .filter_map(|profile| {
            let (_, rest) = profile.id.split_once('/')?;
            Some(rest.rsplit_once('/')?.0.to_string())
        })
        .collect();
    groups.sort();
    groups.dedup();
    let none = (String::new(), "None".to_string());
    let groups = groups.into_iter().map(|group| (group.clone(), group));
    let groups: Vec<_> = std::iter::once(none).chain(groups).collect();
    rsx! {
        h2 { class: "beside-name", "New {sort.one()}" }
        form {
            class: "mark-form",
            novalidate: true,
            onsubmit: move |event| {
                event.prevent_default();
                let name = typed(&event, "name").split_whitespace().collect::<Vec<_>>().join(" ");
                if name.is_empty() {
                    return error.set("A name is needed.".into());
                }
                app.new_profile(sort, name, typed(&event, "group"), drafts.clone());
            },
            Kept { form: form.clone(), name: "name", label: "Name", known: name, capitals: true, first: true }
            Wrong { error: error() }
            if groups.len() > 1 {
                KeptChoice { form: form.clone(), name: "group", label: "Group", choices: groups }
            }
            Buttons { form, add: "Make it" }
        }
    }
}

/// What is wrong with what was typed.
#[component]
fn Wrong(error: String) -> Element {
    rsx! {
        p { class: "wrong", role: "alert", "{error}" }
    }
}

#[component]
fn OneProfile(profile: Profile, shelf: Open) -> Element {
    let app = use_context::<App>();
    let adding = shelf.adding.clone();
    let is_detail = matches!(adding, Some(Adding::Detail(_)));
    let mut buttons = Vec::new();
    if profile.sort == Sort::Character {
        buttons.push(("Quote", Adding::Quote, adding == Some(Adding::Quote)));
    }
    buttons.push(("Note", Adding::Note, adding == Some(Adding::Note)));
    buttons.push(("Detail", Adding::Detail(None), is_detail));
    if profile.sort == Sort::Character {
        let open = adding == Some(Adding::Relationship);
        buttons.push(("Relationship", Adding::Relationship, open));
    }
    let length: usize = profile.sections.iter().map(|s| s.text.len()).sum();
    let done = shelf.done.clone();
    let seen = done.as_ref().and_then(|done| done.section.clone());
    rsx! {
        h2 { class: "beside-name", "{profile.name}" }
        if let Some(lines) = profile.other.clone() {
            TwoVersions { sort: profile.sort, id: profile.id.clone(), lines }
        }
        div { class: "shelf-add", role: "group", aria_label: "Add to this profile",
            for (name , form , open) in buttons {
                button {
                    key: "{name}",
                    r#type: "button",
                    aria_expanded: open,
                    onclick: move |_| app.add((!open).then(|| form.clone())),
                    "{name}"
                }
            }
        }
        match adding.clone() {
            Some(Adding::Quote) => rsx! { QuoteForm { profile: profile.clone() } },
            Some(Adding::Note) => rsx! { NoteForm { profile: profile.clone() } },
            Some(Adding::Relationship) => rsx! { RelationshipForm { profile: profile.clone() } },
            Some(Adding::Detail(key)) => rsx! {
                DetailForm { key: "{key:?}", profile: profile.clone(), chosen: key }
            },
            _ => rsx! {},
        }
        if let Some(done) = done {
            Did { done }
        }
        div { class: "shelf-facts",
            for (detail , text) in profile.shown() {
                button { key: "{detail.key}", r#type: "button", title: "Change it", onclick: move |_| app.add(Some(Adding::Detail(Some(detail.key.into())))),
                    span { "{detail.name}" }
                    span { "{text}" }
                }
            }
        }
        for (at , section) in profile.sections.iter().enumerate() {
            if !section.title.is_empty() || !section.text.is_empty() {
                Part {
                    key: "{at} {section.title}",
                    profile: profile.clone(),
                    section: section.clone(),
                    open: length < SHORT || seen.as_ref() == Some(&section.title),
                    editing: adding == Some(Adding::Section(section.title.clone())),
                }
            }
        }
    }
}

/// What was just done, with a way back.
#[component]
fn Did(done: Done) -> Element {
    let app = use_context::<App>();
    rsx! {
        p { class: "shelf-done", role: "status",
            "{done.text} "
            button { r#type: "button", onclick: move |_| app.undo_done(done.undo.clone()), "Undo" }
        }
    }
}

#[component]
fn TwoVersions(sort: Sort, id: String, lines: Vec<String>) -> Element {
    let app = use_context::<App>();
    let (this, other) = (id.clone(), id);
    let lines: Vec<&String> = lines
        .iter()
        .filter(|line| !line.trim().is_empty())
        .collect();
    rsx! {
        div { class: "conflict", role: "alert",
            p { "This profile was changed on two devices before they could sync, so there are two versions. Below is one of them. Whichever you choose, the other stays in .backups/versions." }
            if lines.is_empty() {
                p { "The other version has nothing that isn't in this one." }
            } else {
                p { "Only in the other version:" }
                ul {
                    for line in lines {
                        li { "{line}" }
                    }
                }
            }
            button { r#type: "button", onclick: move |_| app.choose_profile(sort, this.clone(), false), "Keep this one" }
            button { r#type: "button", onclick: move |_| app.choose_profile(sort, other.clone(), true), "Use the other one" }
        }
    }
}

/* ── The forms ── */

/// A box that remembers what was typed until it is added, also when the form or the app closes.
#[component]
pub fn Kept(
    form: String,
    name: &'static str,
    label: String,
    #[props(default)] hint: String,
    #[props(default)] long: bool,
    #[props(default = 4)] rows: i64,
    #[props(default)] number: bool,
    /// Whether the phone's keyboard starts each word with a capital.
    #[props(default)]
    capitals: bool,
    #[props(default)] first: bool,
    /// What is in it when nothing was typed yet.
    #[props(default)]
    known: String,
) -> Element {
    let app = use_context::<App>();
    let key = format!("{form}{name}");
    let start = use_hook(|| app.draft(&key));
    let start = start.unwrap_or_else(|| known.clone());
    let keep = move |event: Event<FormData>| app.keep_draft(&key, event.value(), &known);
    let mounted = move |event| {
        if first {
            focus(event);
        }
    };
    rsx! {
        label {
            "{label}"
            if long {
                textarea { name, rows, placeholder: hint, initial_value: "{start}", oninput: keep, onmounted: mounted }
            } else {
                input {
                    name,
                    placeholder: hint,
                    inputmode: if number { "numeric" },
                    autocapitalize: if capitals { "words" },
                    initial_value: "{start}",
                    oninput: keep,
                    onmounted: mounted,
                }
            }
        }
    }
}

/// A list to choose from that remembers the choice in the same way. Each choice has the text
/// that is shown after it.
#[component]
fn KeptChoice(
    form: String,
    name: &'static str,
    label: String,
    choices: Vec<(String, String)>,
    #[props(default)] first: bool,
    /// What is chosen when nothing was chosen yet.
    #[props(default)]
    known: String,
    #[props(default)] onchoose: EventHandler<String>,
) -> Element {
    let app = use_context::<App>();
    let key = format!("{form}{name}");
    // Each time this is drawn again, the browser is told what is chosen
    let mut chosen = use_signal(|| app.draft(&key));
    let start = chosen().unwrap_or_else(|| known.clone());
    let keep = move |event: Event<FormData>| {
        chosen.set(Some(event.value()));
        app.keep_draft(&key, event.value(), &known);
        onchoose.call(event.value());
    };
    let mounted = move |event| {
        if first {
            focus(event);
        }
    };
    rsx! {
        label {
            "{label}"
            select { name, onchange: keep, onmounted: mounted,
                for (value , shown) in choices {
                    option { key: "{value}", value: "{value}", selected: value == start, "{shown}" }
                }
            }
        }
    }
}

/// The start of the names of the drafts of a form for a profile.
fn form_name(profile: &Profile, form: &Adding) -> String {
    form.form(&Topic::Profiles(profile.sort), &profile.id)
}

/// The buttons under a form. Cancelling forgets what was typed.
#[component]
fn Buttons(form: String, #[props(default = "Add")] add: &'static str) -> Element {
    let app = use_context::<App>();
    let cancel = move |_| {
        app.drop_drafts(&form);
        app.add(None);
    };
    rsx! {
        div {
            button { r#type: "submit", "{add}" }
            button { r#type: "button", onclick: cancel, "Cancel" }
        }
    }
}

#[component]
fn QuoteForm(profile: Profile) -> Element {
    let app = use_context::<App>();
    let mut error = use_signal(String::new);
    let form = form_name(&profile, &Adding::Quote);
    let name = profile.name.clone();
    let own = form.clone();
    let submit = move |event: Event<FormData>| {
        event.prevent_default();
        let (text, about) = (typed(&event, "text"), typed(&event, "about"));
        if text.trim().is_empty() {
            return error.set("Write what they say first.".into());
        }
        app.add_to_profile(&profile, Change::Quote { text, about }, own.clone());
    };
    rsx! {
        form { class: "mark-form", onsubmit: submit, onmounted: show,
            Kept { form: form.clone(), name: "text", label: "Something {name} says", long: true, first: true }
            Wrong { error: error() }
            Kept { form: form.clone(), name: "about", label: "When, or to whom (optional)", hint: "Such as: to Bob, on the roof" }
            Buttons { form }
        }
    }
}

#[component]
fn NoteForm(profile: Profile) -> Element {
    let app = use_context::<App>();
    let mut error = use_signal(String::new);
    let form = form_name(&profile, &Adding::Note);
    let titles = profile.sections.iter().map(|section| section.title.clone());
    let titles = titles.filter(|title| profiles::takes_notes(title) && title != NOTES);
    let titles: Vec<(String, String)> = std::iter::once(NOTES.to_string())
        .chain(titles)
        .map(|title| (title.clone(), title))
        .collect();
    let own = form.clone();
    let submit = move |event: Event<FormData>| {
        event.prevent_default();
        let text = typed(&event, "text");
        if text.trim().is_empty() {
            return error.set("Write the note first.".into());
        }
        let section = match typed(&event, "section") {
            none if none.is_empty() => NOTES.to_string(),
            section => section,
        };
        app.add_to_profile(&profile, Change::Note { section, text }, own.clone());
    };
    rsx! {
        form { class: "mark-form", onsubmit: submit, onmounted: show,
            Kept { form: form.clone(), name: "text", label: "Note", long: true, first: true }
            Wrong { error: error() }
            if titles.len() > 1 {
                KeptChoice { form: form.clone(), name: "section", label: "Goes under", choices: titles, known: NOTES }
            }
            Buttons { form }
        }
    }
}

#[component]
fn RelationshipForm(profile: Profile) -> Element {
    let app = use_context::<App>();
    let mut error = use_signal(String::new);
    let form = form_name(&profile, &Adding::Relationship);
    let notes = app.notes.read();
    let others = notes.profiles.iter();
    let others: Vec<String> = others
        .filter(|other| other.sort == Sort::Character && other.id != profile.id)
        .map(|other| other.name.clone())
        .collect();
    let mut chosen = use_signal(|| {
        let kept = app.draft(&format!("{form}name"));
        kept.filter(|name| others.contains(name))
            .unwrap_or_default()
    });
    if others.is_empty() {
        return rsx! {
            p { "There is no other character yet. Make a profile for them first." }
        };
    }
    let none = (String::new(), "Choose a character".to_string());
    let others = others.into_iter().map(|other| (other.clone(), other));
    let others: Vec<_> = std::iter::once(none).chain(others).collect();
    let known = profile.relation(&chosen.read());
    let name = profile.name.clone();
    let own = form.clone();
    let already = known.is_some();
    let submit = move |event: Event<FormData>| {
        event.prevent_default();
        let (kind, text) = (typed(&event, "kind"), typed(&event, "text"));
        let name = chosen.read().clone();
        if name.is_empty() {
            return error.set("Choose the other character first.".into());
        }
        if kind.trim().is_empty() && text.trim().is_empty() {
            return error.set("Write what they are to each other, or something about it.".into());
        }
        app.add_to_profile(
            &profile,
            Change::Relationship { name, kind, text },
            own.clone(),
        );
    };
    let other = chosen.read().clone();
    let them = if other.is_empty() {
        "the other character".to_string()
    } else {
        other.clone()
    };
    rsx! {
        form { class: "mark-form", onsubmit: submit, onmounted: show,
            KeptChoice {
                form: form.clone(),
                name: "name",
                label: "{name} and",
                choices: others,
                first: true,
                onchoose: move |other| { error.set(String::new()); chosen.set(other) },
            }
            for other in [other] {
                Kept { key: "{other}", form: "{form}{other}\n", name: "kind", label: "What {them} is to {name}", hint: "Such as: his brother", known: known.clone().unwrap_or_default() }
            }
            Kept { form: form.clone(), name: "text", label: if already { "Something to add about it (optional)" } else { "More about it (optional)" }, long: true }
            Wrong { error: error() }
            Buttons { form }
        }
    }
}

/// Fills in one fact, and checks it.
#[component]
fn DetailForm(profile: Profile, chosen: Option<String>) -> Element {
    let app = use_context::<App>();
    let mut error = use_signal(String::new);
    let sort = profile.sort;
    let details = sort.details();
    let example = match sort {
        Sort::Character => "Such as: hometown",
        Sort::Location => "Such as: who owns it",
    };
    let choose = chosen.is_none();
    let all = form_name(&profile, &Adding::Detail(None));
    let mut key = use_signal(|| {
        // Without a choice it is the one that something was typed in
        let keys = details.iter().map(|detail| detail.key).chain(["other"]);
        let started = |key: &&str| app.has_draft(&format!("{all}{key}\n"));
        let started = keys.into_iter().find(started).unwrap_or(details[0].key);
        chosen.unwrap_or_else(|| started.to_string())
    });
    let form = format!("{all}{key}\n");
    let detail = profile.sort.detail(&key.read());
    let own = form.clone();
    let boxes = profile.clone();
    let submit = move |event: Event<FormData>| {
        event.prevent_default();
        let change = match detail {
            None => {
                let (label, text) = (typed(&event, "label"), typed(&event, "text"));
                let same = details
                    .iter()
                    .find(|detail| detail.name.eq_ignore_ascii_case(label.trim()));
                if let Some(same) = same {
                    let name = same.name;
                    return error.set(format!("“{name}” is in the list above. Choose it there."));
                }
                if label.trim().is_empty() || text.trim().is_empty() {
                    return error.set("Fill in both boxes.".into());
                }
                Change::Other { label, text }
            }
            Some(detail) => {
                let values: Vec<String> = if detail.input == Input::Age && profile.by_act() {
                    ACTS.iter().map(|(act, _)| typed(&event, act)).collect()
                } else {
                    vec![typed(&event, "value")]
                };
                match profiles::check(detail, &values) {
                    Err(wrong) => return error.set(wrong),
                    Ok(value) => Change::Detail {
                        key: detail.key.into(),
                        value,
                    },
                }
            }
        };
        app.add_to_profile(&profile, change, own.clone());
    };
    rsx! {
        form { class: "mark-form", novalidate: true, onsubmit: submit, onmounted: show,
            if choose {
                label {
                    "Detail"
                    select { name: "detail", onmounted: focus, onchange: move |event| { error.set(String::new()); key.set(event.value()) },
                        for detail in details {
                            option { key: "{detail.key}", value: detail.key, selected: *key.read() == detail.key, "{detail.name}" }
                        }
                        option { value: "other", selected: *key.read() == "other", "Something else…" }
                    }
                }
            }
            if let Some(detail) = detail {
                Value { key: "{detail.key}", form: form.clone(), detail, profile: boxes, focused: !choose }
            } else {
                Kept { form: form.clone(), name: "label", label: "What it is", hint: example, first: true }
                Kept { form: form.clone(), name: "text", label: "What it says" }
            }
            Wrong { error: error() }
            Buttons { form, add: "Save" }
        }
    }
}

/// The box or boxes for a fact, with what the file says now.
#[component]
fn Value(form: String, detail: &'static Detail, profile: Profile, focused: bool) -> Element {
    let known = profile.text(detail.key);
    let label = detail.name;
    match detail.input {
        Input::Age if profile.by_act() => rsx! {
            for (at , (act , name)) in ACTS.into_iter().enumerate() {
                Kept { key: "{act}", form: form.clone(), name: act, label: "Age in {name}", number: true, known: profile.age(act), first: focused && at == 0 }
            }
        },
        Input::Choice(choices) => {
            let none = (String::new(), "Not filled in".to_string());
            let choices = choices
                .iter()
                .map(|(code, shown)| (code.to_string(), shown.to_string()));
            let choices: Vec<_> = std::iter::once(none).chain(choices).collect();
            rsx! {
                KeptChoice { form, name: "value", label, choices, known, first: focused }
            }
        }
        Input::Text => rsx! {
            Kept { form, name: "value", label, long: true, rows: 5, known, first: focused }
        },
        input => rsx! {
            Kept {
                form,
                name: "value",
                label,
                number: input == Input::Age,
                hint: if input == Input::Cues { "With a comma between two names" } else { "" },
                known,
                first: focused,
            }
        },
    }
}

/* ── The text ── */

#[component]
fn Part(profile: Profile, section: Section, open: bool, editing: bool) -> Element {
    let app = use_context::<App>();
    let title = section.title.clone();
    let inside = if editing {
        rsx! { SectionForm { profile, section: section.clone() } }
    } else {
        rsx! {
            for (at , piece) in profiles::pieces(&section.text).into_iter().enumerate() {
                Shown { key: "{at}", piece }
            }
            button { r#type: "button", class: "shelf-edit", aria_label: "Edit {section.title}", onclick: move |_| app.add(Some(Adding::Section(title.clone()))), "Edit" }
        }
    };
    if section.title.is_empty() {
        return rsx! {
            div { class: "shelf-part", {inside} }
        };
    }
    rsx! {
        details { class: "shelf-part", open: open || editing,
            summary { "{section.title}" }
            {inside}
        }
    }
}

#[component]
pub fn Shown(piece: Piece) -> Element {
    let text = |words: Vec<Words>| {
        rsx! {
            for words in words {
                if words.bold {
                    strong { "{words.text}" }
                } else {
                    "{words.text}"
                }
            }
        }
    };
    match piece {
        Piece::Head(words) => rsx! { h3 { {text(words)} } },
        Piece::Point(words) => rsx! { p { class: "shelf-point", {text(words)} } },
        Piece::Text(words) => rsx! { p { {text(words)} } },
    }
}

#[component]
fn SectionForm(profile: Profile, section: Section) -> Element {
    let app = use_context::<App>();
    let form = form_name(&profile, &Adding::Section(section.title.clone()));
    let own = form.clone();
    let save = move |(was, now)| {
        let title = section.title.clone();
        app.add_to_profile(&profile, Change::Section { title, was, now }, own.clone());
    };
    rsx! {
        Rewrite { form, label: "The text of this part. Empty it to take the part away.", text: section.text, onsave: save }
    }
}

/// A box with a text that is there already. Saving gives what it said and what it says now.
#[component]
fn Rewrite(
    form: String,
    label: &'static str,
    text: String,
    onsave: EventHandler<(String, String)>,
) -> Element {
    let app = use_context::<App>();
    let (text_key, was_key) = (format!("{form}text"), format!("{form}was"));
    // What the file says now is what gets replaced, even if it changes while this is open
    let was = use_hook(|| text.clone());
    // And this is what it said when the words were typed that are still here
    let since = use_hook(|| {
        let kept = app.draft(&text_key).and(app.draft(&was_key));
        kept.unwrap_or_else(|| was.clone())
    });
    let start = was.clone();
    let changed = (since != was).then(|| was.clone());
    let submit = move |event: Event<FormData>| {
        event.prevent_default();
        let now = typed(&event, "text").replace("\r\n", "\n");
        onsave.call((was.clone(), now));
    };
    rsx! {
        form { class: "mark-form", onsubmit: submit, onmounted: show,
            div { class: "kept-box", oninput: move |_| app.keep(&was_key, since.clone()),
                Kept { form: form.clone(), name: "text", label, long: true, rows: 12, known: start, first: true }
            }
            if let Some(now) = changed {
                p { role: "alert", "This has changed since you started on this. Save puts your words in place of what it says now:" }
                p { class: "changed", "{now}" }
            }
            Buttons { form, add: "Save" }
        }
    }
}

/* ── Ideas and notes ── */

/// The words that a note is about.
#[component]
fn About(scene: String, spot: Spot) -> Element {
    let app = use_context::<App>();
    let there = app.has_spot(&scene, &spot);
    rsx! {
        span { class: "shelf-spot", "{spot.words}" }
        if !there {
            small { "These words aren't in the scene any more." }
        }
    }
}

/// The box to write an idea or a note in, and what was written down before.
#[component]
fn WrittenDown(shelf: Open) -> Element {
    let app = use_context::<App>();
    let mut error = use_signal(String::new);
    // Another box after each idea, because the words in it are the browser's
    let mut count = use_signal(|| 0);
    let form = shelf.topic.new_form(&app.project.read());
    let (own, whole) = (form.clone(), form.clone());
    let scene = match &shelf.topic {
        Topic::Scene { scene } => Some(scene.clone()),
        _ => None,
    };
    let row = scene.as_ref().and_then(|scene| {
        let rows = app.rows();
        rows.into_iter().find(|row| row.id == *scene)
    });
    let (spot, about) = (shelf.spot.clone(), scene.clone().zip(shelf.spot.clone()));
    let label = match (&scene, &spot) {
        (None, _) => "Write anything down. Give it a place later.",
        (_, None) => "A note on the whole scene",
        _ => "A note on these words",
    };
    let submit = move |event: Event<FormData>| {
        event.prevent_default();
        let text = typed(&event, "text");
        if text.trim().is_empty() {
            return error.set("Write something first.".into());
        }
        error.set(String::new());
        app.new_idea(scene.clone(), spot.clone(), text, own.clone(), move || {
            count += 1
        });
    };
    let notes = app.notes.read();
    let done = shelf.done.clone();
    rsx! {
        if let Some(row) = row {
            h2 { class: "beside-name", "{row.label()}" }
        }
        form { class: "mark-form", onsubmit: submit,
            if let Some((scene, spot)) = about {
                p { About { scene, spot } }
            }
            for at in [count()] {
                Kept { key: "{at}", form: form.clone(), name: "text", label, long: true, first: true }
            }
            Wrong { error: error() }
            div {
                button { r#type: "submit", "Keep it" }
                if shelf.spot.is_some() {
                    button { r#type: "button", onclick: move |_| app.set_spot(&whole, None), "Make it about the whole scene" }
                }
            }
        }
        if let Some(done) = done {
            Did { done }
        }
        for idea in notes.written_down(&shelf.topic).cloned() {
            button { key: "{idea.id}", r#type: "button", class: "shelf-one shelf-idea", onclick: move |_| app.open_profile(Some(idea.id.clone())),
                if let Some((scene, spot)) = idea.scene.clone().zip(idea.spot.clone()) {
                    About { scene, spot }
                }
                span { class: "shelf-idea-text", "{idea.text}" }
                if let Some(day) = idea.day() {
                    small { "{day}" }
                }
            }
        }
    }
}

const GOALS: [(Goal, &str); 4] = [
    (Goal::Character, "Character"),
    (Goal::Location, "Location"),
    (Goal::Thread, "Thread"),
    (Goal::Scene, "Scene"),
];

#[component]
fn OneIdea(idea: Idea, adding: Option<Adding>) -> Element {
    let app = use_context::<App>();
    if adding == Some(Adding::Rewrite) {
        let form = Adding::Rewrite.form(&Topic::of(&idea), &idea.id);
        let label = match idea.scene {
            Some(_) => "Your note. Empty it to delete it.",
            None => "Your idea. Empty it to delete it.",
        };
        let (own, text) = (form.clone(), idea.text.clone());
        let save = move |(_, now): (String, String)| {
            if now.trim().is_empty() {
                app.delete_idea(idea.clone());
            } else {
                app.edit_idea(idea.clone(), now, own.clone());
            }
        };
        return rsx! {
            Rewrite { form, label, text, onsave: save }
        };
    }
    let gone = idea.clone();
    let about = idea.scene.clone().zip(idea.spot.clone());
    rsx! {
        if let Some((scene, spot)) = about {
            p { About { scene: scene.clone(), spot: spot.clone() } }
            if app.has_spot(&scene, &spot) {
                button { r#type: "button", class: "shelf-edit", onclick: move |_| app.visit_spot(&scene, &spot), "Show it in the script" }
            }
        }
        p { class: "shelf-idea-text shelf-idea-whole", "{idea.text}" }
        button { r#type: "button", class: "shelf-edit", onclick: move |_| app.add(Some(Adding::Rewrite)), "Edit" }
        " "
        button { r#type: "button", class: "shelf-edit", onclick: move |_| app.delete_idea(gone.clone()), "Delete" }
        if idea.scene.is_none() {
            h2 { "Move it to" }
            div { class: "shelf-add", role: "group", aria_label: "Move it to",
                for (goal , name) in GOALS {
                    button {
                        key: "{name}",
                        r#type: "button",
                        aria_expanded: adding == Some(Adding::Move(goal)),
                        onclick: {
                            let open = adding == Some(Adding::Move(goal));
                            move |_| app.add((!open).then_some(Adding::Move(goal)))
                        },
                        "{name}"
                    }
                }
            }
            if let Some(Adding::Move(goal)) = adding {
                MoveForm { key: "{goal:?}", idea, goal }
            }
        }
    }
}

/// A scene in a list of all of them.
fn scene_name(app: App, row: &Row) -> String {
    let episodes = app.episodes.read();
    let episode = episodes.iter().find(|episode| episode.id == row.episode);
    match episode {
        Some(episode) if episode.number.is_none() => format!("{}: {}", episode.name(), row.title),
        _ if row.episode == UNPLACED => format!("Unplaced: {}", row.title),
        _ => row.label(),
    }
}

/// Asks where exactly an idea goes.
#[component]
fn MoveForm(idea: Idea, goal: Goal) -> Element {
    const NEW: &str = "+new";
    let app = use_context::<App>();
    let mut error = use_signal(String::new);
    let form = Adding::Move(goal).form(&Topic::Ideas, &idea.id);
    let notes = app.notes.read();
    let sort = match goal {
        Goal::Character => Some(Sort::Character),
        Goal::Location => Some(Sort::Location),
        Goal::Thread | Goal::Scene => None,
    };
    let mut there: Vec<(String, String)> = match (goal, sort) {
        (Goal::Scene, _) => {
            let rows = app.rows().into_iter();
            rows.map(|row| (row.id.clone(), scene_name(app, &row)))
                .collect()
        }
        (_, None) => {
            let threads = notes.threads.iter();
            threads.map(|t| (t.id.clone(), t.title.clone())).collect()
        }
        (_, sort) => {
            let profiles = notes.profiles.iter().filter(|p| Some(p.sort) == sort);
            profiles.map(|p| (p.id.clone(), p.name.clone())).collect()
        }
    };
    if goal != Goal::Scene {
        there.sort_by_key(|(_, name)| name.to_lowercase());
    }
    let one = match goal {
        Goal::Scene => "scene",
        Goal::Thread => "thread",
        Goal::Character | Goal::Location => sort.map_or("", Sort::one),
    };
    let new_one = match goal {
        Goal::Scene => "A new scene without a place yet…".to_string(),
        _ => format!("A new {one}…"),
    };
    let first = [
        (String::new(), "Choose one".to_string()),
        (NEW.to_string(), new_one),
    ];
    let choices: Vec<_> = first.into_iter().chain(there.clone()).collect();
    let mut chosen = use_signal(|| {
        let kept = app.draft(&format!("{form}to")).unwrap_or_default();
        let known = choices.iter().any(|(id, _)| *id == kept);
        if known { kept } else { String::new() }
    });
    let new = chosen.read().as_str() == NEW;
    let kinds = [
        ("note", "A note about them"),
        ("quote", "Something they say"),
    ];
    let kinds: Vec<_> = kinds
        .into_iter()
        .map(|(code, name)| (code.to_string(), name.to_string()))
        .collect();
    let submit = move |event: Event<FormData>| {
        event.prevent_default();
        let name = typed(&event, "name");
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        let id = chosen.read().clone();
        if id.is_empty() {
            return error.set(format!("Choose a {one} first."));
        }
        if goal == Goal::Scene {
            let known = there.iter().find(|(other, _)| *other == id);
            let (to, said) = match known {
                Some((_, name)) => (Named::Known(id), format!("It is a note on “{name}” now.")),
                None => {
                    let title = if name.is_empty() {
                        NEW_SCENE.into()
                    } else {
                        name
                    };
                    let said = format!("It is the unplaced scene “{title}” now.");
                    (Named::New(title), said)
                }
            };
            return app.move_idea(idea.clone(), Target::Scene(to), said);
        }
        if new && name.is_empty() {
            return error.set("A name is needed.".into());
        }
        let known = there.iter().find(|(other, _)| *other == id);
        let (to, name) = match known {
            Some((id, name)) => (Named::Known(id.clone()), name.clone()),
            None => (Named::New(name.clone()), name),
        };
        let quote = typed(&event, "kind") == "quote";
        let (target, said) = match sort {
            None if new => (
                Target::Thread(to),
                format!(
                    "It is the thread “{name}” now. Mark the scenes it runs through under Threads."
                ),
            ),
            None => (
                Target::Thread(to),
                format!("Moved to the notes of the thread “{name}”."),
            ),
            Some(_) if quote => (Target::Quote(to), format!("Moved to the quotes of {name}.")),
            Some(sort) => (
                Target::Note(sort, to),
                format!("Moved to the notes of {name}."),
            ),
        };
        app.move_idea(idea.clone(), target, said);
    };
    rsx! {
        form { class: "mark-form", onsubmit: submit, onmounted: show,
            KeptChoice {
                form: form.clone(),
                name: "to",
                label: "Which {one}",
                choices,
                first: true,
                onchoose: move |id| { error.set(String::new()); chosen.set(id) },
            }
            if goal == Goal::Scene {
                p { if new { "These are its first words." } else { "It becomes a note on the scene." } }
            }
            if new {
                Kept { form: form.clone(), name: "name", label: if goal == Goal::Scene { "Title of the scene (optional)" } else { "Name of the new {one}" }, capitals: sort.is_some(), first: true }
            }
            if goal == Goal::Character {
                KeptChoice { form: form.clone(), name: "kind", label: "What it is", choices: kinds, known: "note" }
            }
            Wrong { error: error() }
            Buttons { form, add: "Move it" }
        }
    }
}
