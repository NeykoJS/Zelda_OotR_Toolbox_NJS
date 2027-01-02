//! The language of the interface: French or English. `tr!("français", "English")` for a text written in the code,
//! `trf!("… {x}", "… {x}", …)` for one with values, `t(…)` for the French texts kept in tables (`i18n_table.rs`).
//! French stays the language of the sources: what is kept on disk, sent to a server or compared never depends on this choice.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

#[cfg(not(test))]
static ENGLISH: AtomicBool = AtomicBool::new(false);
#[cfg(not(test))]
fn chosen() -> bool { ENGLISH.load(Ordering::Relaxed) }
#[cfg(not(test))]
pub fn set_english(on: bool) { ENGLISH.store(on, Ordering::Relaxed); }

// The tests run side by side, each in its own thread: each has its own language, French until it says otherwise.
#[cfg(test)]
thread_local! { static ENGLISH: AtomicBool = const { AtomicBool::new(false) }; }
#[cfg(test)]
fn chosen() -> bool { ENGLISH.with(|e| e.load(Ordering::Relaxed)) }
#[cfg(test)]
pub fn set_english(on: bool) { ENGLISH.with(|e| e.store(on, Ordering::Relaxed)); }

// While `both` writes a text twice: the language of the moment, for this thread alone.
thread_local! { static WRITING: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) }; }
pub fn en() -> bool { WRITING.get().unwrap_or_else(chosen) }

/// What `write` gives in French, then in English: for what stays on screen after a change of language.
pub fn both<T>(write: impl Fn() -> T) -> [T; 2] {
    let before = WRITING.get();
    let made = [false, true].map(|english| { WRITING.set(Some(english)); write() });
    WRITING.set(before);
    made
}
/// The one of the two for the language of the moment.
pub fn now<T>(both: &[T; 2]) -> &T { &both[en() as usize] }

/// A text kept in both languages; it reads in the one of the moment.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Words([String; 2]);
impl Words { pub fn of<S: Into<String>>(write: impl Fn() -> S) -> Self { Words(both(|| write().into())) } }
impl std::ops::Deref for Words { type Target = str; fn deref(&self) -> &str { now(&self.0) } }
impl std::fmt::Display for Words { fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { f.write_str(self) } }
impl From<String> for Words { fn from(text: String) -> Self { Words([text.clone(), text]) } }

#[macro_export]
macro_rules! tr {
    ($fr:expr, $en:expr $(,)?) => { if $crate::i18n::en() { $en } else { $fr } };
}

/// Both texts take the same values. When they do not: `trf!(("…", a, b), ("…", a))`.
#[macro_export]
macro_rules! trf {
    (($($fr:tt)+), ($($en:tt)+) $(,)?) => { if $crate::i18n::en() { format!($($en)+) } else { format!($($fr)+) } };
    ($fr:literal, $en:literal $($rest:tt)*) => { if $crate::i18n::en() { format!($en $($rest)*) } else { format!($fr $($rest)*) } };
}

/// The choice kept in the Toolbox's settings; without one, French when the computer is in French, else English.
pub fn choose(kept: Option<&str>) {
    set_english(match kept { Some("fr") => false, Some("en") => true, _ => !system_is_french() });
}

pub fn system_is_french() -> bool {
    // The language of the Windows interface; 0x0C: French, whatever the country.
    #[cfg(windows)]
    unsafe { return windows_sys::Win32::Globalization::GetUserDefaultUILanguage() & 0x3FF == 0x0C; }
    #[allow(unreachable_code)]
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty()).is_some_and(|v| v.to_lowercase().starts_with("fr"))
}

/// Mark of the plural: from 2 in French, for anything but 1 in English.
pub fn many(n: usize) -> bool { if en() { n != 1 } else { n > 1 } }
pub fn s(n: usize) -> &'static str { if many(n) { "s" } else { "" } }
pub fn plural(n: usize, one: &str, more: &str) -> String { format!("{n} {}", if many(n) { more } else { one }) }

static TABLE: LazyLock<HashMap<&'static str, &'static str>> = LazyLock::new(|| super::i18n_table::ENGLISH.iter().copied().collect());

/// A text of a table, known by its French. One that is not in the table stays as it is.
pub fn t(fr: &str) -> &str {
    if !en() { return fr; }
    TABLE.get(fr).copied().unwrap_or(fr)
}
pub fn known(fr: &str) -> bool { TABLE.contains_key(fr) }

/// A progress message of a job. They travel in French: the scenes of `forge` and `smith` know them by their first words.
pub fn progress(message: &str) -> String {
    if !en() || known(message) { return t(message).to_string(); }
    match message.split_once(" : ") { Some((head, rest)) if known(head) => format!("{}: {rest}", t(head)), _ => message.to_string() }
}

/// `text` without its first words, which the log wrote in the language of the moment.
pub fn strip<'a>(text: &'a str, fr: &str, en: &str) -> Option<&'a str> { text.strip_prefix(fr).or_else(|| text.strip_prefix(en)) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_language_follows_the_choice() {
        assert_eq!((tr!("Oui", "Yes"), trf!("{} trouvé", "{} found", 3), many(0), t("Objets")), ("Oui", "3 trouvé".to_string(), false, "Objets"));
        choose(Some("en"));
        assert_eq!((tr!("Oui", "Yes"), trf!("{} trouvé", "{} found", 3), many(0), t("Objets")), ("Yes", "3 found".to_string(), true, "Items"));
        assert_eq!(progress("Compression des fichiers : 3/9"), "Compressing files: 3/9");
        assert_eq!(progress("Lecture du jeu…"), "Reading the game…");
        choose(Some("fr"));
        assert!(!en());
    }

    #[test]
    fn a_kept_text_follows_a_later_choice() {
        let name = "Link";
        let inner = Words::of(|| tr!("fermé", "closed"));
        let text = Words::of(|| trf!("Déconnecté de {name} ({inner})", "Disconnected from {name} ({inner})"));
        assert_eq!(text.to_string(), "Déconnecté de Link (fermé)");
        set_english(true);
        assert_eq!(text.to_string(), "Disconnected from Link (closed)");
    }

    /// Every text that stays in French in the code is known in English: the tables, and the progress messages.
    #[test]
    fn every_text_has_its_english() {
        for (fr, en) in super::super::i18n_table::ENGLISH { assert!(!en.is_empty() && fr.matches('\n').count() == en.matches('\n').count(), "{fr}"); }
        let mut seen = std::collections::HashSet::new();
        for (fr, _) in super::super::i18n_table::ENGLISH { assert!(seen.insert(fr), "{fr} is there twice"); }
        // What the sources leave in French, outside `tr!` and `trf!`: progress messages, and the tables shown with `t`.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let literal = regex::Regex::new(r#""((?:[^"\\]|\\.)*)""#).unwrap();
        let tables = ["newseed.rs", "help.rs", "saves.rs", "forge.rs", "smith.rs", "map.rs", "icons.rs", "map_index.rs", "new_seed.rs", "qol_install.rs", "pipeline.rs", "apworld.rs", "mods_overview.rs"];
        let mut missing = vec![];
        for dir in ["gui", "tracker", "randomizer", "archipelago", "."] {
            for file in std::fs::read_dir(root.join(dir)).unwrap().flatten().filter(|f| tables.iter().any(|t| f.file_name() == **t)) {
                let text = std::fs::read_to_string(file.path()).unwrap();
                for line in text.split("#[cfg(test)]").next().unwrap().lines().filter(|l| !["//", "tr!(", "trf!(", "write_error_log", "strip("].iter().any(|k| l.contains(k))) {
                    for m in literal.captures_iter(line) {
                        let fr = m[1].replace("\\n", "\n").replace("\\\"", "\"");
                        if fr.contains(['é', 'è', 'à', 'ê', 'ç', 'ô', 'û', 'î', 'œ', 'É', 'Â', 'Œ']) && !known(&fr) && !known(fr.split(" : ").next().unwrap()) && !super::super::i18n_table::ENGLISH.iter().any(|(k, _)| k.starts_with(&fr)) { missing.push(format!("{}: {fr}", file.path().display())); }
                    }
                }
            }
        }
        // A folder or a file keeps its name in both languages: the playthroughs are found again after a change.
        for dir in ["gui", "tracker", "randomizer", "archipelago", "."] {
            for file in std::fs::read_dir(root.join(dir)).unwrap().flatten().filter(|f| f.path().is_file() && f.file_name() != *"i18n.rs") {
                let text = std::fs::read_to_string(file.path()).unwrap();
                assert!(!["join(tr!", "join(trf!", "join(&trf!", "join(format!(tr!"].iter().any(|k| text.contains(k)), "{}", file.path().display());
            }
        }
        assert!(missing.is_empty(), "{missing:#?}");
    }
}
