//! New versions published on GitHub: one anonymous question to the public list of releases.
//! Nothing about the player, the PC or the game is sent, and nothing is downloaded or installed:
//! the player is taken to the page of the releases.
use crate::versions::{is_newer, is_prerelease, version_key};
use anyhow::{Context, Result};
use parking_lot::Mutex;
use serde_json::Value;
use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

const API: &str = "https://api.github.com/repos/NeykoJS/Zelda_OotR_Toolbox_NJS/releases?per_page=20";
/// The only page opened: an address found in the answer is never followed.
pub const PAGE: &str = "https://github.com/NeykoJS/Zelda_OotR_Toolbox_NJS/releases";
/// GitHub refuses a request without a client name. The same for everyone, without the version.
const CLIENT: &str = "OoT-Remake-Toolbox";
/// A longer answer is not a list of 20 releases.
const LONGEST: u64 = 4 << 20;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State { #[default] Unknown, Checking, UpToDate, Available(String), Failed }

/// The latest check, shared with the thread that makes it.
#[derive(Clone, Default)]
pub struct Checker(Arc<Mutex<State>>);

impl Checker {
    pub fn state(&self) -> State { self.0.lock().clone() }

    /// Ask GitHub on another thread, so a slow or missing connection never holds the window.
    pub fn start(&self, tests: bool, ctx: egui::Context) {
        {
            let mut s = self.0.lock();
            if *s == State::Checking { return; }
            *s = State::Checking;
        }
        let shared = self.0.clone();
        std::thread::spawn(move || {
            // Developer aid: another list of releases (OOT_TOOLBOX_UPDATES=http://…), to see each answer on screen.
            let url = std::env::var("OOT_TOOLBOX_UPDATES").unwrap_or_else(|_| API.into());
            // Without internet is a normal way to play: no error log.
            *shared.lock() = match check(&url, tests, crate::paths::VERSION) {
                Ok(Some(v)) => State::Available(v),
                Ok(None) => State::UpToDate,
                Err(_) => State::Failed,
            };
            ctx.request_repaint();
        });
    }
}

/// The newest version published at `url`, when it is newer than `current`.
pub fn check(url: &str, tests: bool, current: &str) -> Result<Option<String>> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(6)).timeout(Duration::from_secs(12)).user_agent(CLIENT).build();
    let answer = agent.get(url).set("Accept", "application/vnd.github+json").call()?;
    let mut raw = vec![];
    answer.into_reader().take(LONGEST).read_to_end(&mut raw)?;
    let list: Value = serde_json::from_slice(&raw)?;
    Ok(newest(list.as_array().context("not a list of releases")?, tests).filter(|v| is_newer(v, current)))
}

/// The highest version of the list, without the « v » of its tag. `tests`: pre-releases too.
fn newest(list: &[Value], tests: bool) -> Option<String> {
    list.iter()
        .filter(|r| r["draft"].as_bool() != Some(true))
        .filter_map(|r| Some((r["tag_name"].as_str()?.trim(), r["prerelease"].as_bool() == Some(true))))
        .filter(|(tag, pre)| tests || !(*pre || is_prerelease(tag)))
        .filter_map(|(tag, _)| Some((version_key(tag)?, tag.trim_start_matches('v').chars().take(24).collect::<String>())))
        .max_by(|a, b| a.0.cmp(&b.0)).map(|(_, v)| v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;

    /// A server that gives one answer; returns its address and what it was asked.
    fn server(status: &str, body: &str) -> (String, std::thread::JoinHandle<String>) {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/releases", l.local_addr().unwrap());
        let answer = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        (url, std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut asked = vec![];
            let mut b = [0u8; 1024];
            while !asked.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = s.read(&mut b).unwrap();
                if n == 0 { break; }
                asked.extend_from_slice(&b[..n]);
            }
            s.write_all(answer.as_bytes()).unwrap();
            String::from_utf8(asked).unwrap()
        }))
    }

    fn releases() -> Vec<Value> {
        vec![json!({"tag_name": "v1.10.0-beta.1", "prerelease": true}), json!({"tag_name": "v1.9.0"}), json!({"tag_name": "v1.10.0"}),
             json!({"tag_name": "v2.0.0", "draft": true}), json!({"tag_name": "v1.11.0-rc.1", "prerelease": true}), json!({"tag_name": "nouveautes"})]
    }

    #[test]
    fn takes_the_highest_version_and_leaves_tests_out() {
        assert_eq!(newest(&releases(), false).as_deref(), Some("1.10.0"));
        assert_eq!(newest(&releases(), true).as_deref(), Some("1.11.0-rc.1"));
        assert_eq!(newest(&[], true), None);
    }

    #[test]
    fn asks_without_saying_anything_about_the_player() {
        let (url, asked) = server("200 OK", &Value::from(releases()).to_string());
        assert_eq!(check(&url, false, "1.9.0").unwrap().as_deref(), Some("1.10.0"));
        let asked = asked.join().unwrap();
        let mut names: Vec<String> = asked.lines().skip(1).filter_map(|l| Some(l.split_once(':')?.0.to_lowercase())).collect();
        names.sort();
        assert_eq!(names, ["accept", "accept-encoding", "host", "user-agent"]);
        assert!(asked.contains("OoT-Remake-Toolbox\r\n") && !asked.contains(crate::paths::VERSION));
    }

    #[test]
    fn nothing_new_or_nobody_there() {
        for current in ["1.10.0", "1.12.0"] {
            assert_eq!(check(&server("200 OK", &Value::from(releases()).to_string()).0, false, current).unwrap(), None);
        }
        assert!(check(&server("403 Forbidden", "{}").0, false, "1.0.0").is_err());
        assert!(check(&server("200 OK", "<html>portail wifi</html>").0, false, "1.0.0").is_err());
        assert!(check(&server("200 OK", "{}").0, false, "1.0.0").is_err());
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert!(check(&format!("http://{free}/"), false, "1.0.0").is_err());
    }
}
