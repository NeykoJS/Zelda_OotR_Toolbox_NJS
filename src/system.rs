//! Emulators recognised among running processes.
use std::collections::BTreeSet;
use std::sync::Mutex;

pub const EMULATOR_EXES: &[&str] = &["lichii.exe", "ryuchii.exe", "eden.exe", "yuzu.exe", "suyu.exe", "citron.exe", "sudachi.exe"];
pub const EXTRA_EMULATORS_KEY: &str = "extra_emulators";

static EXTRA: Mutex<Option<BTreeSet<String>>> = Mutex::new(None);

pub fn file_name_win(part: &str) -> String {
    let s = part.trim().trim_matches('"');
    s.rsplit(['\\', '/']).next().unwrap_or("").to_string()
}

pub fn parse_exe_names(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for part in text.replace(';', ",").replace('\n', ",").split(',') {
        let name = file_name_win(part).to_lowercase();
        if !name.is_empty() { names.insert(if name.ends_with(".exe") { name } else { name + ".exe" }); }
    }
    names
}

pub fn set_extra_emulators(text: &str) { *EXTRA.lock().unwrap() = Some(parse_exe_names(text)); }

pub fn emulator_exes() -> BTreeSet<String> {
    let mut extra = EXTRA.lock().unwrap();
    if extra.is_none() {
        let text = crate::pyjson::read(&crate::paths::state_dir().join("gui_state.json")).ok()
            .and_then(|v| v.get(EXTRA_EMULATORS_KEY).and_then(|x| x.as_str()).map(String::from)).unwrap_or_default();
        *extra = Some(parse_exe_names(&text));
    }
    let mut all: BTreeSet<String> = EMULATOR_EXES.iter().map(|s| s.to_string()).collect();
    all.extend(extra.as_ref().unwrap().iter().cloned());
    all
}

pub fn plain_name(name: &str) -> String {
    let n = file_name_win(name).to_lowercase();
    n.strip_suffix(".exe").map(String::from).unwrap_or(n)
}
