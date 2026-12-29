//! The things only the window itself can do: checking spelling, noticing that it is used
//! again, and closing after a save.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use dioxus::core::{Runtime, current_scope_id};
use dioxus::desktop::tao::platform::unix::WindowExtUnix;
use dioxus::desktop::window;
use dioxus::prelude::*;
use gtk::gdk::EventType;
use gtk::glib::Propagation;
use gtk::prelude::{GtkWindowExt, WidgetExt};
use tokio::time::{sleep, timeout};
use webkit2gtk::{WebContextExt, WebViewExt};
use wry::WebViewExtUnix;

use crate::state::{App, Notice};

pub fn prepare(app: App) {
    if let Some(context) = window().webview.webview().context() {
        context.set_spell_checking_languages(&["en_US", "en_GB"]);
        context.set_spell_checking_enabled(true);
    }
    let (runtime, scope) = (Runtime::current(), current_scope_id());
    window()
        .gtk_window()
        .connect_is_active_notify(move |window| {
            if window.is_active() {
                runtime.in_scope(scope, || app.returned());
            }
        });
    save_before_closing(app);
}

/// Closing the window saves first. When that fails the window stays open and says so;
/// closing it again without a new change gives up.
fn save_before_closing(app: App) {
    let told = Rc::new(Cell::new(None));
    let saving = Rc::new(Cell::new(false));
    let runtime = Runtime::current();
    let scope = current_scope_id();
    // Dioxus can close its window or hide it when asked to close, but not keep it. GTK shows
    // every event here first, so the request stops before Dioxus hears of it.
    window().gtk_window().connect_event(move |_, event| {
        if event.event_type() != EventType::Delete || told.get() == Some(app.edits()) {
            return Propagation::Proceed;
        }
        if saving.replace(true) {
            return Propagation::Stop;
        }
        let (told, saving) = (told.clone(), saving.clone());
        runtime.in_scope(scope, || {
            spawn(async move {
                // The last keys may still be on their way to the typing area and back
                let pause = "await new Promise((done) => setTimeout(done, 150)); return 1";
                let _ = timeout(Duration::from_millis(1500), document::eval(pause).join::<u8>()).await;
                sleep(Duration::from_millis(30)).await;
                if app.save_all().await {
                    window().close();
                    return;
                }
                saving.set(false);
                told.set(Some(app.edits()));
                let mut notice = app.notice;
                notice.set(Some(Notice {
                    text: "Some words aren't saved yet. Look at the message at the top right. Close the window again to close it without saving them.".into(),
                    undo: None,
                }));
            });
        });
        Propagation::Stop
    });
}
