//! Application version numbers: parsing and semver order (pre-releases before their release).
use regex::Regex;
use std::cmp::Ordering;

pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let re = Regex::new(r"^v?(\d+)(?:\.(\d+))?(?:\.(\d+))?").unwrap();
    let c = re.captures(text.trim())?;
    let g = |i| c.get(i).map(|m: regex::Match| m.as_str().parse().unwrap_or(0)).unwrap_or(0);
    Some((g(1), g(2), g(3)))
}

pub fn is_prerelease(text: &str) -> bool {
    Regex::new(r"^v?\d+(?:\.\d+){0,2}-\S").unwrap().is_match(text.trim())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrePart { Num(u64), Text(String) }
impl PartialOrd for PrePart { fn partial_cmp(&self, o: &Self) -> Option<Ordering> { Some(self.cmp(o)) } }
impl Ord for PrePart {
    fn cmp(&self, o: &Self) -> Ordering {
        match (self, o) {
            (PrePart::Num(a), PrePart::Num(b)) => a.cmp(b),
            (PrePart::Num(_), PrePart::Text(_)) => Ordering::Less,
            (PrePart::Text(_), PrePart::Num(_)) => Ordering::Greater,
            (PrePart::Text(a), PrePart::Text(b)) => a.cmp(b),
        }
    }
}

pub type VersionKey = ((u64, u64, u64), u8, Vec<PrePart>);

pub fn version_key(text: &str) -> Option<VersionKey> {
    let core = parse_version(text)?;
    let re = Regex::new(r"^v?\d+(?:\.\d+){0,2}-([0-9A-Za-z.-]+)").unwrap();
    match re.captures(text.trim()) {
        None => Some((core, 1, vec![])),
        Some(c) => {
            let parts = c[1].split('.').filter(|p| !p.is_empty()).map(|p| {
                if p.chars().all(|ch| ch.is_ascii_digit()) { PrePart::Num(p.parse().unwrap_or(0)) } else { PrePart::Text(p.to_lowercase()) }
            }).collect();
            Some((core, 0, parts))
        }
    }
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (version_key(candidate), version_key(current)) { (Some(a), Some(b)) => a > b, _ => false }
}

pub fn is_newer_than_app(candidate: &str) -> bool { is_newer(candidate, crate::paths::VERSION) }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn order() {
        assert!(is_newer("1.2.0", "1.2.0-rc.1"));
        assert!(is_newer("1.2.0-beta.2", "1.2.0-beta.1"));
        assert!(is_newer("1.2.0-rc.1", "1.2.0-beta.9"));
        assert!(!is_newer("0.8.5", "0.8.5"));
        assert!(is_newer("v0.9", "0.8.5"));
    }
}
