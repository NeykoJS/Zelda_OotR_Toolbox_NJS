//! Item forms of the remake and derived actors (game/item_forms.py): names and rules.
//! The pack builders (build_pack, add_rsdb_rows) live with the patches.
use crate::catalog::{tokens, traps};
use crate::formats::byml::{self, Node};
use anyhow::{bail, Result};

pub const WORLD_PREFIX: &str = "Obj_Rando_";
pub const WATER_PREFIX: &str = "Obj_RandoWater_";
pub const WATER_DROP_PREFIX: &str = "Obj_RandoWaterDrop_";
pub const SHOP_PREFIX: &str = "Shop_Rando_";
pub const KIT_SUFFIX: &str = "_GS";
pub const WORLD_TEMPLATE: &str = "Obj_Token_Gold";
pub const DROP_PREFIX: &str = "Obj_RandoDrop_";
pub const DROP_TEMPLATE: &str = "Obj_DekuNut";
pub const DROP_TEMPLATE_DROPPED: &[&str] = &["CaptureRef"];
pub const SHOP_TEMPLATE: &str = "Shop_ArrowBundle_01";
pub const SHOP_PRICE: i64 = 10;
pub const RSDB_TABLES: &[&str] = &["ActorInfo", "GameActorInfo", "PouchActorInfo"];
pub const MODEL_KEYS: &[&str] = &["FmdbName", "ModelProjectName", "ModelAabbMax", "ModelAabbMin", "ModelVariationFmabName",
    "AnimationResources", "ASInfoAutoPlayMaterials", "ELinkUserName"];

/// Canonical actor → native world pickup (Python order).
pub const NATIVE_WORLD: &[(&str, &str)] = &[
    ("TBox_Rupee_Green", "Obj_Rupee_Green"), ("TBox_Rupee_Blue", "Obj_Rupee_Blue"), ("TBox_Rupee_Red", "Obj_Rupee_Red"),
    ("TBox_Rupee_Purple", "Obj_Rupee_Purple"), ("TBox_Rupee_Gold", "Obj_Rupee_Gold"),
    ("Obj_Heart_Piece", "Obj_Heart_Piece"), ("Obj_Heart_Container", "Obj_Heart_Container"), ("Obj_Heart", "Obj_Heart"), ("Item_Token_Gold", "Obj_Token_Gold"),
    ("TBox_Shield_Deku", "Obj_Shield_Deku"), ("TBox_Shield_Hylian", "Obj_Shield_Hylian"),
    ("Item_BombBundle_Small", "Obj_Bomb"), ("Item_DekuStickBundle_Small", "Obj_DekuStick"),
    ("TBox_DekuNutBundle", "Obj_DekuNut"), ("TBox_DekuSeedBundle", "Obj_DekuSeed"),
    ("TBox_ArrowBundle_Small", "Obj_ArrowBundle_Small"), ("TBox_ArrowBundle_Medium", "Obj_ArrowBundle_Medium"),
    ("TBox_ArrowBundle_Large", "Obj_ArrowBundle_Large"), ("Item_BombchuBundle_Small", "Obj_Bombchu"),
    ("Tbox_MagicJar_Large", "Obj_MagicJar_Large"), ("Item_ScrubBusinessSeed", "Obj_ScrubBusinessSeed"),
];

pub fn native_world(canonical: &str) -> Option<&'static str> { NATIVE_WORLD.iter().find(|(c, _)| *c == canonical).map(|(_, w)| *w) }
/// Native world pickup → canonical actor (last wins, as the dict comprehension).
pub fn world_canonical(world: &str) -> Option<&'static str> { NATIVE_WORLD.iter().rev().find(|(_, w)| *w == world).map(|(c, _)| *c) }

pub const GROUND_LIFT: &[(&str, f64)] = &[(WORLD_TEMPLATE, 0.25)];
pub const LIFT_MARGIN: f64 = 0.05;
pub const MODEL_BOTTOM: &[(&str, f64)] = &[
    ("Item_AgonyStone", -0.046), ("Item_Arrow_Fire", -0.235), ("Item_Arrow_Ice", -0.228), ("Item_Arrow_Light", -0.377),
    ("Item_Arrow_Normal", -0.043), ("Item_Bomb", -0.120), ("Item_Boomerang", -0.031), ("Item_Bottle", -0.088),
    ("Item_Bottle_BigPoe", -0.088), ("Item_Bottle_BlueFire", -0.088), ("Item_Bottle_BluePotion", -0.088),
    ("Item_Bottle_Bug", -0.088), ("Item_Bottle_Fairy", -0.088), ("Item_Bottle_Fish", -0.088),
    ("Item_Bottle_GreenPotion", -0.088), ("Item_Bottle_HalfMilk", -0.088), ("Item_Bottle_Letter", -0.088),
    ("Item_Bottle_Milk", -0.088), ("Item_Bottle_Poe", -0.088), ("Item_Bottle_RedPotion", -0.088),
    ("Item_BrokenSword", -0.067), ("Item_BulletBag_Large", -0.099), ("Item_BulletBag_Medium", -0.042),
    ("Item_BulletBag_Small", -0.022), ("Item_ClaimCheck", -0.225), ("Item_DekuSeed", -0.130), ("Item_DekuStick", -0.382),
    ("Item_DekuStickBundle_Small", -0.382), ("Item_DinFire", -0.333), ("Item_Dungeon_Compass", -0.033),
    ("Item_Dungeon_Map", -0.213), ("Item_EyeDrop", -0.109), ("Item_EyeballFrog", -0.112),
    ("Item_FairyBless_DefenseDouble", -0.285), ("Item_FairyBless_MP", -0.285), ("Item_FairyBless_MPDouble", -0.285),
    ("Item_FaroreWind", -0.333), ("Item_FishingRod", -0.187), ("Item_Gauntlet_Goron", -0.034), ("Item_Hammer", -0.276),
    ("Item_Hookshot", -0.152), ("Item_Longshot", -0.152), ("Item_MagicBean", -0.108), ("Item_Mask_Bunny", -0.056),
    ("Item_Mask_Gerudo", -0.091), ("Item_Mask_Goron", -0.084), ("Item_Mask_Keaton", -0.087), ("Item_Mask_Skull", -0.074),
    ("Item_Mask_Spooky", -0.099), ("Item_Mask_Truth", -0.080), ("Item_Mask_Zora", -0.113), ("Item_Medal_Fire", -0.183),
    ("Item_Medal_Forest", -0.183), ("Item_Medal_Light", -0.183), ("Item_Medal_Shadow", -0.183),
    ("Item_Medal_Spirit", -0.183), ("Item_Medal_Water", -0.181), ("Item_NayruLove", -0.333),
    ("Item_Ocarina_Fairy", -0.046), ("Item_Ocarina_Time", -0.048), ("Item_OddMushroom", -0.129),
    ("Item_PoacherSaw", -0.031), ("Item_Prescription", -0.210), ("Item_Quiver_Large", -0.064), ("Item_Range_Bow", -0.056),
    ("Item_Range_SlingShot", -0.090), ("Item_Shield_Mirror", -0.057), ("Item_StickBag_Large", -0.037),
    ("Item_Sword_Biggoron", -0.067), ("Item_Sword_BrokenGiant", -0.067), ("Item_Sword_Giant", -0.262),
    ("Item_Sword_Kokiri", -0.040), ("Item_Rando_MasterSword", -0.051),
    ("Item_Token_Gerudo", -0.268), ("Item_Wallet_Medium", -0.037), ("Dm_Item_Sheik_Harp", -0.250),
    ("TBox_ArrowBundle_Large", -0.164), ("TBox_ArrowBundle_Medium", -0.093), ("TBox_ArrowBundle_Small", -0.102),
    ("TBox_DekuSeedBundle", -0.130), ("TBox_Shield_Deku", -0.036), ("TBox_Shield_Hylian", -0.078),
];
pub const MODEL_PREFIXES: &[(&str, &str)] = &[("Item_Soul_", "Obj_Spirit_Poe"), ("Item_AP_", "Item_Medal_Fire"),
    ("Item_KeyRing_", "Item_Dungeon_SmallKey"), ("Item_BossKey_", "Item_Dungeon_BossKey"),
    ("Item_Map_", "Item_Dungeon_Map"), ("Item_Compass_", "Item_Dungeon_Compass"),
    ("Item_Melody_", "Dm_Item_Sheik_Harp")];
pub const SAME_MODEL: &[(&str, &str)] = &[("Weapon_Range_SlingShot", "Item_Range_SlingShot"), ("Weapon_Range_Bow", "Item_Range_Bow")];

pub fn model_of(canonical: &str) -> String {
    if let Some(family) = tokens::token_family(canonical) {
        let model = tokens::family(family).unwrap().3;
        return SAME_MODEL.iter().find(|(a, _)| *a == model).map(|(_, b)| *b).unwrap_or(model).to_string();
    }
    for (prefix, model) in MODEL_PREFIXES { if canonical.starts_with(prefix) { return model.to_string(); } }
    canonical.to_string()
}

/// Python `round(x, n)` (round-half-even on the decimal value, via correctly rounded formatting).
pub fn py_round(x: f64, n: usize) -> f64 {
    let s = format!("{:.*}", n, x);
    s.parse().unwrap_or(x)
}

/// Height to add to a freestanding spot whose `before` pickup becomes `after`.
pub fn ground_lift(before: &str, after: &str) -> Result<f64> {
    if before == after { return Ok(0.0); }
    if let Some((_, h)) = GROUND_LIFT.iter().find(|(a, _)| *a == after) { return Ok(*h); }
    if !(after.starts_with(WORLD_PREFIX) || after.starts_with(WATER_PREFIX)) { return Ok(0.0); }
    let model = model_of(&canonical_of(after)?);
    Ok(match MODEL_BOTTOM.iter().find(|(m, _)| *m == model) {
        None => 0.0,
        Some((_, bottom)) => py_round(-bottom * world_scale(after)? + LIFT_MARGIN, 3),
    })
}

pub const WORLD_SIZE: f64 = 0.35;
pub const MAX_WORLD_SCALE: f64 = 3.0;
pub const SMALL_MODELS: &[(&str, f64)] = &[
    ("Item_AgonyStone", 0.078), ("Item_Gauntlet_Goron", 0.108), ("Item_Dungeon_Compass", 0.170),
    ("Item_Ocarina_Fairy", 0.235), ("Item_Ocarina_Time", 0.245), ("Item_Stone_Water", 0.246), ("Item_Bottle", 0.259),
    ("Item_Bottle_Letter", 0.259), ("Item_Bottle_Milk", 0.260), ("Item_Stone_Fire", 0.259), ("Item_Stone_Forest", 0.261),
    ("Item_BombBag_Small", 0.261), ("Item_ZeldaLetter", 0.267), ("Item_Range_SlingShot", 0.302),
];

pub fn world_scale(actor: &str) -> Result<f64> {
    if !(actor.starts_with(WORLD_PREFIX) || actor.starts_with(WATER_PREFIX)) { return Ok(1.0); }
    let model = model_of(&canonical_of(actor)?);
    Ok(match SMALL_MODELS.iter().find(|(m, _)| *m == model) {
        None => 1.0,
        Some((_, extent)) => py_round(MAX_WORLD_SCALE.min(WORLD_SIZE / extent), 2),
    })
}

/// `y + height` rounded as the map's 32-bit float stores it.
pub fn lifted(y: f64, height: f64) -> f64 { ((y + height) as f32) as f64 }

pub fn keeps_token_links(template: &str, source_has_sound: bool) -> bool { template == WORLD_TEMPLATE && !source_has_sound }

pub const GLOW_ACTOR: &str = WORLD_TEMPLATE;
pub const GLOW_PACK: &str = WORLD_TEMPLATE;
pub fn glow_elink() -> String { format!("Component/ELink/{GLOW_ACTOR}.engine__component__ELinkParam.bgyml") }
pub const BORROWED_EFFECTS: &[&str] = &["Item_Medal_Forest"];
pub const GLOWING_PREFIXES: &[&str] = &["Item_Stone_"];

pub fn own_effect(canonical: &str, user: Option<&str>) -> bool {
    match user { Some(u) if !u.is_empty() => !BORROWED_EFFECTS.contains(&u) || u == canonical, _ => false }
}

pub fn glows_by_itself(canonical: &str, user: Option<&str>) -> bool {
    own_effect(canonical, user) && (native_world(canonical).is_some() || GLOWING_PREFIXES.iter().any(|p| canonical.starts_with(p)))
}

pub fn keeps_own_effect(derived: &str, canonical: &str, user: Option<&str>) -> bool {
    if is_underwater(derived) { glows_by_itself(canonical, user) } else { own_effect(canonical, user) }
}

fn kit_native(actor: &str) -> Option<&str> {
    let native = actor.strip_suffix(KIT_SUFFIX)?;
    if world_canonical(native).is_some() && native != WORLD_TEMPLATE { Some(native) } else { None }
}

pub fn is_world_derived(actor: &str) -> bool {
    [WORLD_PREFIX, WATER_PREFIX, DROP_PREFIX, WATER_DROP_PREFIX].iter().any(|p| actor.starts_with(p)) || kit_native(actor).is_some()
}

pub fn underwater_actor(actor: &str) -> String {
    for (dry, wet) in [(WORLD_PREFIX, WATER_PREFIX), (DROP_PREFIX, WATER_DROP_PREFIX)] {
        if let Some(rest) = actor.strip_prefix(dry) { return format!("{wet}{rest}"); }
    }
    actor.to_string()
}

pub fn is_underwater(actor: &str) -> bool { actor.starts_with(WATER_PREFIX) || actor.starts_with(WATER_DROP_PREFIX) }

pub fn world_template(derived: &str) -> &'static str {
    if derived.starts_with(DROP_PREFIX) || derived.starts_with(WATER_DROP_PREFIX) { DROP_TEMPLATE } else { WORLD_TEMPLATE }
}

pub fn is_derived(actor: &str) -> bool { actor.starts_with(SHOP_PREFIX) || is_world_derived(actor) }

/// Actor giving `canonical` through a location of the given form.
pub fn form_actor(canonical: &str, form: &str, skulltula_drop: bool) -> Result<String> {
    match form {
        "chest" | "event" => Ok(canonical.to_string()),
        "world" => {
            let native = native_world(canonical);
            Ok(match native {
                Some(n) if n == WORLD_TEMPLATE || !skulltula_drop => n.to_string(),
                Some(n) => format!("{n}{KIT_SUFFIX}"),
                None => format!("{WORLD_PREFIX}{canonical}"),
            })
        }
        "shop" => Ok(if canonical.starts_with("Shop_") { canonical.to_string() } else { format!("{SHOP_PREFIX}{canonical}") }),
        _ => bail!("Forme inconnue : {form}"),
    }
}

pub const OCARINAS: &[&str] = &["Item_Ocarina_Fairy", "Item_Ocarina_Time"];
pub const OCARINA_SITES: &[&str] = &["LW Gift from Saria", "HF Ocarina of Time Item"];
pub const BIG_CHEST_ONLY: &[&str] = &["Item_Dungeon_BossKey"];
pub const BIG_CHEST_ACTORS: &[&str] = &["Obj_TBox_A_02", "Obj_TBox_A_03"];

/// Whether an item can be given by a location of `form` (statically).
pub fn can_take(canonical: &str, form: &str, ap: &[String], actor: &str) -> bool {
    if BIG_CHEST_ONLY.contains(&canonical) { return form == "chest" && BIG_CHEST_ACTORS.iter().any(|p| actor.starts_with(p)); }
    if OCARINAS.contains(&canonical) { return form == "world" || (form == "event" && ap.iter().any(|l| OCARINA_SITES.contains(&l.as_str()))); }
    if canonical.starts_with("Shop_") { return form == "shop"; }
    if canonical.starts_with("Item_AP_") { return form == "chest" || form == "world"; }
    if traps::is_trap_actor(canonical) { return form == "chest" || form == "world"; }
    if canonical.starts_with("Item_Soul_") { return form == "chest" || form == "world"; }
    true
}

pub fn derived_actors<'a, I: IntoIterator<Item = &'a str>>(actors: I) -> Vec<String> {
    let set: std::collections::BTreeSet<String> = actors.into_iter().filter(|a| is_derived(a)).map(String::from).collect();
    set.into_iter().collect()
}

pub fn canonical_of(derived: &str) -> Result<String> {
    if let Some(native) = kit_native(derived) { return Ok(world_canonical(native).unwrap().to_string()); }
    for prefix in [WORLD_PREFIX, WATER_PREFIX, DROP_PREFIX, WATER_DROP_PREFIX, SHOP_PREFIX] {
        if let Some(rest) = derived.strip_prefix(prefix) { return Ok(rest.to_string()); }
    }
    bail!("Not a derived actor: {derived}")
}

// ------------------------------------------------------------------ packs
pub type Pack = Vec<(String, Vec<u8>)>;

pub fn pack_get<'a>(pack: &'a Pack, path: &str) -> Option<&'a Vec<u8>> { pack.iter().find(|(p, _)| p == path).map(|(_, d)| d) }

/// `?Component/X.bgyml` or `Work/Component/X.gyml` → path inside a pack.
pub fn pack_path(r: &str) -> Option<String> {
    if let Some(rest) = r.strip_prefix('?') { return Some(rest.to_string()); }
    if r.starts_with("Work/") && r.ends_with(".gyml") { return Some(format!("{}.bgyml", &r[5..r.len() - 5])); }
    None
}

/// Components of an actor, `$parent` chain merged (child wins).
pub fn resolve_components(pack: &Pack, actor: &str) -> Result<Vec<(String, Node)>> {
    let mut path = Some(format!("Actor/{actor}.engine__actor__ActorParam.bgyml"));
    let mut chain = vec![];
    while let Some(p) = path {
        let Some(raw) = pack_get(pack, &p) else { bail!("Actor parameters not found: {p}") };
        let document = byml::load(raw)?.root;
        path = document.get("$parent").and_then(|v| v.as_str()).and_then(pack_path);
        chain.push(document);
    }
    let mut components: Vec<(String, Node)> = vec![];
    for document in chain.iter().rev() {
        if let Some(Node::Map(m)) = document.get("Components") {
            for (k, v) in m {
                match components.iter_mut().find(|(x, _)| x == k) { Some(slot) => slot.1 = v.clone(), None => components.push((k.clone(), v.clone())) }
            }
        }
    }
    Ok(components)
}
