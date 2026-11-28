//! What Moraen keeps between runs, in the player's state folder:
//! `$XDG_STATE_HOME/moraen`, else `~/.local/state/moraen` (Linux),
//! `~/Library/Application Support/moraen` (macOS), `%LocalAppData%\moraen`
//! (Windows); `MORAEN_STATE` points somewhere else.
//!
//! - `best`: the best score, one line `score <n>`.
//! - `caves/`: the player's own caves from the editor, and cave files or
//!   level sets dropped there to play (see `import.rs`).

use std::path::PathBuf;

pub fn dir() -> Option<PathBuf> {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = env("MORAEN_STATE") {
        return Some(d);
    }
    // tests never touch the player's own folder
    if cfg!(test) {
        return None;
    }
    let base = if cfg!(windows) {
        env("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_STATE_HOME").or_else(|| env("HOME").map(|h| h.join(".local/state")))
    };
    Some(base?.join("moraen"))
}

pub fn parse_best(text: &str) -> u32 {
    text.lines().find_map(|l| l.strip_prefix("score ")).and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

pub fn best() -> u32 {
    dir().and_then(|d| std::fs::read_to_string(d.join("best")).ok()).map_or(0, |t| parse_best(&t))
}

/// Keep `score` if it beats the best; true when it did.
pub fn offer_best(score: u32) -> bool {
    if score == 0 || score <= best() {
        return false;
    }
    if let Some(d) = dir() {
        let r = std::fs::create_dir_all(&d).and_then(|_| std::fs::write(d.join("best"), format!("score {score}\n")));
        match r {
            Ok(()) => log::info!("new best score {score}"),
            Err(e) => log::warn!("could not save the best score: {e}"),
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_score_file_is_one_line() {
        assert_eq!(parse_best("score 1234\n"), 1234);
        assert_eq!(parse_best(""), 0);
        assert_eq!(parse_best("nonsense"), 0);
    }
}
