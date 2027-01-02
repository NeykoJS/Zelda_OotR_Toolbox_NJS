//! The hints the server keeps for our slot, as the map shows them. They are only what the server
//! has already told the player: nothing here asks it what a place holds.
use serde_json::Value;

/// The server's data key with the hints of a slot (those it finds and those it receives).
pub const KEY: &str = "_read_hints_";
const AVOID: i64 = 20;

pub fn key(team: i64, slot: i64) -> String { format!("{KEY}{team}_{slot}") }

/// A place of our world that a hint speaks of.
#[derive(Clone, PartialEq, Debug)]
pub struct Hint {
    /// Name of the item in its own game, and whether that game is ours.
    pub item: String,
    pub ours: bool,
    /// Who it is for; empty: us.
    pub player: String,
    /// Marked as not worth the trip (the server does it for traps).
    pub avoid: bool,
}

/// A hint about our world that is still to be found, in the server's numbers.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Told { pub location: i64, pub item: i64, pub receiver: i64, pub avoid: bool }

/// The hints of the server's list about places of `slot`, without those already found.
pub fn read(list: &Value, slot: i64) -> Vec<Told> {
    list.as_array().into_iter().flatten().filter(|h| h["finding_player"].as_i64() == Some(slot) && h["found"].as_bool() != Some(true))
        .filter_map(|h| Some(Told { location: h["location"].as_i64()?, item: h["item"].as_i64()?, receiver: h["receiving_player"].as_i64()?, avoid: h["status"].as_i64() == Some(AVOID) })).collect()
}

/// The server's answer to a request, in the language of the moment; words it may change stay as they came.
pub fn answer(text: &str) -> String {
    if crate::i18n::en() { return text.to_string(); }
    let n: Vec<&str> = text.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).collect();
    let quoted = || text.split_once('"').and_then(|(_, r)| r.rsplit_once('"')).map(|(q, _)| q).unwrap_or("?");
    match (text, n.as_slice()) {
        (t, [have, need]) if t.starts_with("You can't afford the hint.") => format!("Pas assez de points pour cet indice : tu en as {have}, il en faut {need}."),
        (t, [have, need]) if t.starts_with("There may be more hintables, however, you cannot afford") => format!("Il y en a peut-être d'autres, mais il te reste {have} points et un indice en coûte {need}."),
        (t, _) if t.starts_with("There may be more hintables, you can rerun") => "Il y en a peut-être d'autres : redemande pour en savoir plus.".into(),
        (t, _) if t.starts_with("Hint was previously used") => "Cet indice était déjà connu : il n'a rien coûté.".into(),
        (t, _) if t.starts_with("Nothing found for recognized item name") => format!("Cet objet n'est pas dans cette partie : {}.", quoted()),
        (t, _) if t.ends_with("is marked as non-hintable.") => format!("Cette partie ne donne pas d'indice sur cet objet : {}.", quoted()),
        _ => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_of_the_server() {
        // Words of MultiServer.py 0.6.8.
        let poor = "You can't afford the hint. You have 3 points and need at least 36.";
        assert_eq!(answer(poor), "Pas assez de points pour cet indice : tu en as 3, il en faut 36.");
        assert_eq!(answer("There may be more hintables, however, you cannot afford to pay for any more.  You have 2 and need at least 36."), "Il y en a peut-être d'autres, mais il te reste 2 points et un indice en coûte 36.");
        assert_eq!(answer("Nothing found for recognized item name \"Bow\". Item appears to not exist in this multiworld."), "Cet objet n'est pas dans cette partie : Bow.");
        assert_eq!(answer("Something new"), "Something new");
        crate::i18n::set_english(true);
        assert_eq!(answer(poor), poor);
    }
}
