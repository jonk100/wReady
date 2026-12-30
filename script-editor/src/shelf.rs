//! The characters and locations of a script: the lists, a profile, and the small forms that
//! add something to it.

use dioxus::prelude::*;

use crate::profiles::{
    self, ACTS, Change, Detail, Input, NOTES, Piece, Profile, Section, Sort, Words,
};
use crate::state::{Adding, App, Shelf};
use crate::view::{focus, show, typed};

/// Profiles with less text than this are shown whole.
const SHORT: usize = 1500;

#[component]
pub fn Profiles() -> Element {
    let app = use_context::<App>();
    let Some(shelf) = app.shelf.read().clone() else {
        return rsx! {};
    };
    let notes = app.notes.read();
    // It is gone when making it was undone, or when the other computer deleted it
    let open = notes
        .profiles
        .iter()
        .find(|profile| profile.sort == shelf.sort && Some(&profile.id) == shelf.open.as_ref());
    let inside = open.is_some() || shelf.adding.is_some();
    rsx! {
        aside { class: "shelf", "data-open": "true", aria_label: "Characters and locations",
            div { class: "shelf-top",
                if inside {
                    button { r#type: "button", onclick: move |_| app.shelf_back(), if open.is_some() && shelf.adding.is_some() { "‹ Back" } else { "‹ {shelf.sort.plural()}" } }
                } else {
                    for sort in Sort::ALL {
                        button {
                            r#type: "button",
                            aria_pressed: sort == shelf.sort,
                            onclick: move |_| app.show_sort(sort),
                            "{sort.plural()}"
                        }
                    }
                }
                button { r#type: "button", class: "shelf-close", onclick: move |_| app.close_shelf(), "Close" }
            }
            if let Some(profile) = open {
                OneProfile { key: "{profile.id}", profile: profile.clone(), shelf: shelf.clone() }
            } else if let Some(Adding::Profile(name)) = shelf.adding.clone() {
                NewProfile { sort: shelf.sort, name }
            } else {
                List { key: "{shelf.sort.folder()}", sort: shelf.sort }
            }
        }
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
                app.new_profile(sort, name, typed(&event, "group"));
            },
            label {
                "Name"
                input { name: "name", initial_value: "{name}", autocapitalize: "words", onmounted: focus }
            }
            Wrong { error: error() }
            if !groups.is_empty() {
                label {
                    "Group"
                    select { name: "group",
                        option { value: "", "None" }
                        for group in groups {
                            option { key: "{group}", value: "{group}", "{group}" }
                        }
                    }
                }
            }
            div {
                button { r#type: "submit", "Make it" }
                button { r#type: "button", onclick: move |_| app.add(None), "Cancel" }
            }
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
fn OneProfile(profile: Profile, shelf: Shelf) -> Element {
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
            p { class: "shelf-done", role: "status",
                "{done.text} "
                button { r#type: "button", onclick: move |_| app.undo_done(done.undo.clone()), "Undo" }
            }
        }
        div { class: "shelf-facts",
            for (detail , text) in profile.shown() {
                button { key: "{detail.key}", r#type: "button", title: "Change it", onclick: move |_| app.add(Some(Adding::Detail(Some(detail.key)))),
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

/// A box that remembers what was typed until it is added, also when the form is closed.
#[component]
fn Kept(
    form: String,
    name: &'static str,
    label: String,
    #[props(default)] hint: &'static str,
    #[props(default)] long: bool,
    #[props(default)] first: bool,
    /// What is in it when nothing was typed yet.
    #[props(default)]
    known: String,
) -> Element {
    let app = use_context::<App>();
    let key = format!("{form}{name}");
    let start = use_hook(|| Some(app.draft(&key)).filter(|text| !text.is_empty()));
    let start = start.unwrap_or(known);
    let keep = move |event: Event<FormData>| app.keep_draft(&key, event.value());
    let mounted = move |event| {
        if first {
            focus(event);
        }
    };
    rsx! {
        label {
            "{label}"
            if long {
                textarea { name, rows: 4, placeholder: hint, initial_value: "{start}", oninput: keep, onmounted: mounted }
            } else {
                input { name, placeholder: hint, initial_value: "{start}", oninput: keep, onmounted: mounted }
            }
        }
    }
}

/// The start of the names of the drafts of a form.
fn form_name(profile: &Profile, form: &str) -> String {
    format!("{} {} {form} ", profile.sort.folder(), profile.id)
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
    let form = form_name(&profile, "quote");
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
    let form = form_name(&profile, "note");
    let titles = profile.sections.iter().map(|section| section.title.clone());
    let titles: Vec<String> = titles
        .filter(|title| profiles::takes_notes(title) && title != NOTES)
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
            if !titles.is_empty() {
                label {
                    "Goes under"
                    select { name: "section",
                        option { value: NOTES, "{NOTES}" }
                        for title in titles {
                            option { key: "{title}", value: "{title}", "{title}" }
                        }
                    }
                }
            }
            Buttons { form }
        }
    }
}

#[component]
fn RelationshipForm(profile: Profile) -> Element {
    let app = use_context::<App>();
    let mut error = use_signal(String::new);
    let mut chosen = use_signal(String::new);
    let form = form_name(&profile, "relationship");
    let notes = app.notes.read();
    let others = notes.profiles.iter();
    let others: Vec<String> = others
        .filter(|other| other.sort == Sort::Character && other.id != profile.id)
        .map(|other| other.name.clone())
        .collect();
    if others.is_empty() {
        return rsx! {
            p { "There is no other character yet. Make a profile for them first." }
        };
    }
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
            label {
                "{name} and"
                select { name: "name", onmounted: focus, onchange: move |event| { error.set(String::new()); chosen.set(event.value()) },
                    option { value: "", "Choose a character" }
                    for other in others {
                        option { key: "{other}", value: "{other}", "{other}" }
                    }
                }
            }
            for other in [other] {
                Kept { key: "{other}", form: "{form}{other} ", name: "kind", label: "What {them} is to {name}", hint: "Such as: his brother", known: known.clone().unwrap_or_default() }
            }
            Kept { form: form.clone(), name: "text", label: if already { "Something to add about it (optional)" } else { "More about it (optional)" }, long: true }
            Wrong { error: error() }
            Buttons { form }
        }
    }
}

/// Fills in one fact, and checks it.
#[component]
fn DetailForm(profile: Profile, chosen: Option<&'static str>) -> Element {
    let app = use_context::<App>();
    let mut error = use_signal(String::new);
    let sort = profile.sort;
    let details = sort.details();
    let example = match sort {
        Sort::Character => "Such as: hometown",
        Sort::Location => "Such as: who owns it",
    };
    let mut key = use_signal(|| chosen.unwrap_or(details[0].key).to_string());
    let form = form_name(&profile, "detail");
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
            if chosen.is_none() {
                label {
                    "Detail"
                    select { name: "detail", onmounted: focus, onchange: move |event| { error.set(String::new()); key.set(event.value()) },
                        for detail in details {
                            option { key: "{detail.key}", value: detail.key, "{detail.name}" }
                        }
                        option { value: "other", "Something else…" }
                    }
                }
            }
            if let Some(detail) = detail {
                Value { key: "{detail.key}", detail, profile: boxes, focused: chosen.is_some() }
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
fn Value(detail: &'static Detail, profile: Profile, focused: bool) -> Element {
    let mounted = move |event| {
        if focused {
            focus(event);
        }
    };
    let now = profile.text(detail.key);
    let name = detail.name;
    match detail.input {
        Input::Age if profile.by_act() => rsx! {
            for (at , (act , name)) in ACTS.into_iter().enumerate() {
                label { key: "{act}",
                    "Age in {name}"
                    input { name: act, inputmode: "numeric", initial_value: profile.age(act), onmounted: move |event| if at == 0 { mounted(event) } }
                }
            }
        },
        Input::Choice(choices) => rsx! {
            label {
                "{name}"
                select { name: "value", onmounted: mounted,
                    option { value: "", "Not filled in" }
                    for (code , shown) in choices.iter() {
                        option { key: "{code}", value: *code, selected: *code == now, "{shown}" }
                    }
                }
            }
        },
        Input::Text => rsx! {
            label {
                "{name}"
                textarea { name: "value", rows: 5, initial_value: "{now}", onmounted: mounted }
            }
        },
        input => rsx! {
            label {
                "{name}"
                input {
                    name: "value",
                    inputmode: if input == Input::Age { "numeric" },
                    placeholder: if input == Input::Cues { "With a comma between two names" },
                    initial_value: "{now}",
                    onmounted: mounted,
                }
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
fn Shown(piece: Piece) -> Element {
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
    // The text it started from, even if the file changes in the meantime
    let was = use_hook(|| section.text.clone());
    let start = was.clone();
    let submit = move |event: Event<FormData>| {
        event.prevent_default();
        let change = Change::Section {
            title: section.title.clone(),
            was: was.clone(),
            now: typed(&event, "text").replace("\r\n", "\n"),
        };
        app.add_to_profile(&profile, change, String::from("section "));
    };
    rsx! {
        form { class: "mark-form", onsubmit: submit, onmounted: show,
            label {
                "The text of this part. Empty it to take the part away."
                textarea { name: "text", rows: 12, initial_value: "{start}", onmounted: focus }
            }
            Buttons { form: "section ", add: "Save" }
        }
    }
}
