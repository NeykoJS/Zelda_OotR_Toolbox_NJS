// The logic world of the remake (regions, helpers, locations, items, remake layer), embedded.
use serde_json::{Map, Value};
use once_cell::sync::Lazy;

macro_rules! w { ($p:literal) => { include_str!(concat!("../../data/logic_world/", $p)) }; }

const REGION_FILES: &[(&str, &str)] = &[
    ("Overworld.json", w!("regions/Overworld.json")),
    ("Bosses.json", w!("regions/Bosses.json")),
    ("Deku Tree.json", w!("regions/Deku Tree.json")),
    ("Dodongos Cavern.json", w!("regions/Dodongos Cavern.json")),
    ("Jabu Jabus Belly.json", w!("regions/Jabu Jabus Belly.json")),
    ("Forest Temple.json", w!("regions/Forest Temple.json")),
    ("Fire Temple.json", w!("regions/Fire Temple.json")),
    ("Water Temple.json", w!("regions/Water Temple.json")),
    ("Shadow Temple.json", w!("regions/Shadow Temple.json")),
    ("Spirit Temple.json", w!("regions/Spirit Temple.json")),
    ("Bottom of the Well.json", w!("regions/Bottom of the Well.json")),
    ("Ice Cavern.json", w!("regions/Ice Cavern.json")),
    ("Gerudo Training Ground.json", w!("regions/Gerudo Training Ground.json")),
    ("Ganons Castle.json", w!("regions/Ganons Castle.json")),
];
