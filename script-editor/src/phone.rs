//! What Android does differently from the desktop.

use std::path::PathBuf;

use crate::state::App;

/// The folder in the phone's own storage that is kept the same as on the computers.
pub fn folder() -> PathBuf {
    let folder = PathBuf::from("/storage/emulated/0/wReady");
    // So that it is there to choose in Syncthing. Opening the script says so if it is empty.
    let _ = std::fs::create_dir_all(folder.join("src/content"));
    folder
}

pub fn downloads() -> PathBuf {
    PathBuf::from("/storage/emulated/0/Download")
}

/// The typing area tells when the app goes to the background and comes back.
pub fn prepare(_: App) {}
