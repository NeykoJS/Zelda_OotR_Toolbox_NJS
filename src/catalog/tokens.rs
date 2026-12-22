//! Progressive families and their token actors (catalog/tokens.py).

/// Family → remake actors in upgrade order (Python dict order).
pub const PROGRESSIVE: &[(&str, &[&str])] = &[
    ("Progressive Hookshot", &["Item_Hookshot", "Item_Longshot"]),
    ("Progressive Strength Upgrade", &["Item_Gauntlet_Goron", "Item_Gauntlet_Silver", "Item_Gauntlet_Gold"]),
    ("Bomb Bag", &["Item_BombBag_Small", "Item_BombBag_Medium", "Item_BombBag_Large"]),
    ("Bow", &["Item_Range_Bow", "Item_Quiver_Medium", "Item_Quiver_Large"]),
    ("Slingshot", &["Item_Range_SlingShot", "Item_BulletBag_Medium", "Item_BulletBag_Large"]),
    ("Progressive Scale", &["Item_Scale_Silver", "Item_Scale_Gold"]),
    ("Progressive Wallet", &["Item_Wallet_Medium", "Item_Wallet_Large"]),
    ("Deku Stick Capacity", &["Item_StickBag_Medium", "Item_StickBag_Large"]),
    ("Deku Nut Capacity", &["Item_NutBag_Medium", "Item_NutBag_Large"]),
    ("Magic Meter", &["Item_FairyBless_MP", "Item_FairyBless_MPDouble"]),
    ("Ocarina", &["Item_Ocarina_Fairy", "Item_Ocarina_Time"]),
];
pub const TOKEN_PREFIX: &str = "Item_Prog_";
pub const APPLIED_PREFIX: &str = "RandoProg.";
/// Family → (actor code, English name, French name, actor lending its model).
pub const FAMILIES: &[(&str, (&str, &str, &str, &str))] = &[
    ("Progressive Hookshot", ("Hookshot", "Hookshot", "Grappin", "Item_Hookshot")),
    ("Progressive Strength Upgrade", ("Strength", "Strength", "Force", "Item_Gauntlet_Goron")),
    ("Bomb Bag", ("BombBag", "Bomb Bag", "Sac de bombes", "Item_BombBag_Small")),
    ("Bow", ("Bow", "Bow", "Arc", "Weapon_Range_Bow")),
    ("Slingshot", ("Slingshot", "Slingshot", "Lance-pierre", "Weapon_Range_SlingShot")),
    ("Progressive Scale", ("Scale", "Scale", "Écaille", "Item_Scale_Silver")),
    ("Progressive Wallet", ("Wallet", "Wallet", "Bourse", "Item_Wallet_Medium")),
    ("Deku Stick Capacity", ("Sticks", "Deku Sticks", "Bâtons Mojo", "Item_StickBag_Medium")),
    ("Deku Nut Capacity", ("Nuts", "Deku Nuts", "Noix Mojo", "Item_NutBag_Medium")),
    ("Magic Meter", ("Magic", "Magic", "Magie", "Item_FairyBless_MP")),
    ("Ocarina", ("Ocarina", "Ocarina", "Ocarina", "Item_Ocarina_Fairy")),
];

pub fn progressive(family: &str) -> Option<&'static [&'static str]> {
    PROGRESSIVE.iter().find(|(f, _)| *f == family).map(|(_, a)| *a)
}

pub fn is_progressive(item: &str) -> bool { progressive(item).is_some() }

pub fn family(family: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    FAMILIES.iter().find(|(f, _)| *f == family).map(|(_, v)| *v)
}

pub fn token_actor(family_name: &str, number: usize) -> String {
    format!("{TOKEN_PREFIX}{}_{number}", family(family_name).map(|f| f.0).unwrap_or(family_name))
}

/// Family of a token actor, or None.
pub fn token_family(actor: &str) -> Option<&'static str> {
    let rest = actor.strip_prefix(TOKEN_PREFIX)?;
    let (code, number) = match rest.rfind('_') { Some(i) => (&rest[..i], &rest[i + 1..]), None => ("", rest) };
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) { return None; }
    FAMILIES.iter().find(|(_, v)| v.0 == code).map(|(f, _)| *f)
}

pub fn is_token(actor: &str) -> bool { token_family(actor).is_some() }
pub fn applied_flag(token: &str) -> String { format!("{APPLIED_PREFIX}{token}") }
pub fn got_flag(token: &str) -> String { format!("IsGet.{token}") }
