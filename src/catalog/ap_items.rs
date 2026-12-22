//! Items of other Archipelago players (catalog/ap_items.py).
use sha2::{Digest, Sha256};

pub const PREFIX: &str = "Archipelago: ";
pub const ACTOR_PREFIX: &str = "Item_AP_";

pub fn is_ap_item(item: &str) -> bool { item.starts_with(PREFIX) }
pub fn ap_item(label: &str) -> String { format!("{PREFIX}{label}") }
/// Pouch actor of an Archipelago item: stable, independent of the order of the items.
pub fn ap_actor(item: &str) -> String { format!("{ACTOR_PREFIX}{}", &hex::encode(Sha256::digest(item.as_bytes()))[..12]) }
pub fn is_ap_actor(actor: &str) -> bool { actor.starts_with(ACTOR_PREFIX) }
