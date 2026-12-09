//! User data lives in `~/.flikk/`, or `$FLIKK_HOME` when set.
//! Nothing is ever written next to sources or inside a repository; the only
//! files written elsewhere are the ones the user saves there (`.flikk`
//! projects, exports).

use std::path::PathBuf;

pub fn home() -> PathBuf {
    if let Some(dir) = std::env::var_os("FLIKK_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    let user = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .unwrap_or_else(|| ".".into());
    PathBuf::from(user).join(".flikk")
}

/// Created on first use.
fn sub(name: &str) -> PathBuf {
    let dir = home().join(name);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn database() -> PathBuf {
    let _ = std::fs::create_dir_all(home());
    home().join("flikk.db")
}

/// Per-project data that stays with the user, not the `.flikk` file (chats),
/// keyed by project id.
pub fn projects() -> PathBuf {
    sub("projects")
}

/// Unsaved changes of open projects, for crash recovery.
pub fn autosave() -> PathBuf {
    sub("autosave")
}

/// Timed copies of saved projects.
pub fn backups() -> PathBuf {
    sub("backups")
}

/// FX programs, presets and sounds shared by every project.
pub fn library() -> PathBuf {
    sub("library")
}

/// Skills the user runs from the chat as `/name`, one Markdown file each.
pub fn skills() -> PathBuf {
    sub("skills")
}

/// Styles the user picks in the chat composer, one Markdown file each.
pub fn styles() -> PathBuf {
    sub("styles")
}

/// Proxies, collages, waveforms, analysis results; keyed by fingerprint.
pub fn cache() -> PathBuf {
    sub("cache")
}

/// The models that run on this machine, downloaded when asked for.
pub fn models() -> PathBuf {
    sub("models")
}

/// Audio of the library's sounds, in a folder per content, and voice
/// samples: inside the library, so its folder holds all of it.
pub fn assets() -> PathBuf {
    let dir = library().join("assets");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Music, sound effects, voiceovers, videos and pictures providers made,
/// each with a `.json` of how, and pictures made with the ChatGPT plan.
pub fn generated() -> PathBuf {
    sub("generated")
}

/// Pictures and videos the agent took from the web for the pool.
pub fn web() -> PathBuf {
    sub("web")
}

/// Fonts and pictures the agent copied out of a chat's attachments, so the
/// project keeps them when the attached folder moves.
pub fn attached() -> PathBuf {
    sub("attached")
}

/// API keys, owner-only, where the system has no credential store.
pub fn credentials() -> PathBuf {
    let _ = std::fs::create_dir_all(home());
    home().join("credentials.json")
}

pub fn logs() -> PathBuf {
    sub("logs")
}

/// A new version of Flikk, downloaded and unpacked before it replaces the
/// installed one.
pub fn updates() -> PathBuf {
    sub("updates")
}
