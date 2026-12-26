//! Enemy soul families, soul items and the names of their generated actors and events.
use crate::tables;
use serde_json::Value;

const M: &str = "catalog.souls";

/// (family id, French label, Gyaml prefixes, boss room AP region or None)
pub fn families() -> Vec<(String, String, Vec<String>, Option<String>)> {
    tables::get(M, "FAMILIES").as_array().cloned().unwrap_or_default().iter().map(|f| (
        f[0].as_str().unwrap_or("").into(), f[1].as_str().unwrap_or("").into(),
        f[2].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
        f[3].as_str().map(String::from),
    )).collect()
}

pub fn family_of(actor: &str) -> Option<String> {
    let exceptions = tables::str_list(M, "EXCLUDED_EXCEPTIONS");
    if !exceptions.iter().any(|e| e == actor) && tables::str_list(M, "EXCLUDED_MARKERS").iter().any(|m| actor.contains(m.as_str())) { return None; }
    let mut best: Option<(String, usize)> = None;
    for (family, _, prefixes, _) in families() {
        for prefix in prefixes {
            if (actor == prefix || actor.starts_with(&format!("{prefix}_"))) && best.as_ref().map(|b| prefix.len() > b.1).unwrap_or(true) {
                best = Some((family.clone(), prefix.len()));
            }
        }
    }
    best.map(|b| b.0)
}

pub fn soul_item(key: &str) -> String { format!("Soul ({key})") }

fn key_of(item: &str) -> &str { item.strip_prefix("Soul (").and_then(|s| s.strip_suffix(')')).unwrap_or(item) }

pub fn soul_actor(item: &str) -> String {
    let key = key_of(item);
    if let Some(folder) = key.strip_prefix("Region:") {
        let codes = tables::str_map(M, "REGION_CODES");
        return format!("Item_Soul_R_{}", codes.get(folder).cloned().unwrap_or_else(|| folder.to_string()));
    }
    format!("Item_Soul_{key}")
}

pub fn soul_label(item: &str) -> String { format!("Soul: {}", soul_name(item, false)) }

/// The soul item behind a label written in a seed: `"Soul: Skulltula"` -> `"Soul (Skulltula)"`.
pub fn item_of_label(label: &str) -> Option<String> {
    let name = label.strip_prefix("Soul: ")?;
    let regions = tables::str_map(M, "REGION_CODES").into_iter().map(|(folder, _)| format!("Region:{folder}"));
    families().into_iter().map(|f| f.0).chain(regions).map(|k| soul_item(&k)).find(|i| soul_name(i, false) == name)
}

fn spaced(name: &str) -> String {
    name.chars().enumerate().map(|(i, c)| if c.is_uppercase() && i > 0 { format!(" {c}") } else { c.to_string() }).collect()
}

/// Display name of the soul (without the "Soul" prefix).
pub fn soul_name(item: &str, french: bool) -> String {
    let key = key_of(item);
    if let Some(folder) = key.strip_prefix("Region:") {
        let table = if french { "REGION_LABELS" } else { "ENGLISH_REGIONS" };
        return tables::str_map(M, table).get(folder).cloned().unwrap_or_else(|| if french { folder.to_string() } else { spaced(folder) });
    }
    if french {
        return families().into_iter().find(|f| f.0 == key).map(|f| f.1).unwrap_or_else(|| key.to_string());
    }
    tables::str_map(M, "ENGLISH_FAMILIES").get(key).cloned().unwrap_or_else(|| spaced(key))
}

pub fn soul_event_name(actor: &str) -> String { format!("RandoSoul_{}.event.root", actor.strip_prefix("Item_Soul_").unwrap_or(actor)) }
pub fn soul_event_member(actor: &str) -> String { format!("AI/{}.ainb", soul_event_name(actor)) }
pub fn soul_event_ain(actor: &str) -> String { format!("Work/AI/Root/Event/{}.ain", soul_event_name(actor)) }

pub fn flag_prefix() -> &'static str { tables::get(M, "FLAG_PREFIX").as_str().unwrap_or("IsGet.") }
pub fn _unused(_: &Value) {}
