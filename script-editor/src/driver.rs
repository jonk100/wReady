//! Lets `tests/screens.rs` use the window. It is only in the app when that is built for those
//! tests, with the feature `screens`.
//!
//! Each line that comes in is JavaScript for the page, as a JSON string. Each line that goes
//! out is what it answered.

use std::io::Write;
use std::sync::mpsc::{TryRecvError, channel};
use std::time::Duration;

use dioxus::desktop::{LogicalSize, window};
use dioxus::prelude::document;
use serde_json::{Value, json};

pub async fn obey() {
    if let Ok(size) = std::env::var("WREADY_SCREEN")
        && let Some((width, height)) = size.split_once('x')
        && let (Ok(width), Ok(height)) = (width.parse::<f64>(), height.parse::<f64>())
    {
        window().set_inner_size(LogicalSize::new(width, height));
    }
    let (tell, orders) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if tell.send(line).is_err() {
                return;
            }
        }
    });
    loop {
        let line = match orders.try_recv() {
            Ok(line) => line,
            Err(TryRecvError::Empty) => {
                tokio::time::sleep(Duration::from_millis(5)).await;
                continue;
            }
            // The test is over
            Err(TryRecvError::Disconnected) => std::process::exit(0),
        };
        let answer = match serde_json::from_str::<String>(&line) {
            Ok(script) => match document::eval(&script).join::<Value>().await {
                Ok(answer) => answer,
                Err(error) => json!({ "error": error.to_string() }),
            },
            Err(error) => json!({ "error": error.to_string() }),
        };
        println!("{answer}");
        let _ = std::io::stdout().flush();
    }
}
