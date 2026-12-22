//! Songs drawn as Sheik's harp, one colour per song (patching/song_models.py).
use crate::formats::byml::{self, Node};
use crate::patching::item_build::{get, put, Files, NewFiles, ReadRaw};
use anyhow::{anyhow, bail, Result};
use std::collections::BTreeMap;

const HARP_ACTOR: &str = "Dm_Item_Sheik_Harp";
const HARP_FMDB: &str = "Item_Harp_Sheik";
const SHADER_NAMES: &str = "Shader/ExternalBinaryString.bfres.zs";
const MATERIAL: &str = "Mt_Harp_Sheik";
const FLOAT4: u16 = 15;
const ACTOR_INFO: &str = "RSDB/ActorInfo.Product.111.rstbl.byml.zs";

pub const SONG_COLOURS: &[(&str, [u8; 3])] = &[
    ("Item_Melody_ZeldaLullaby", [255, 120, 200]), ("Item_Melody_EponaSong", [240, 95, 40]),
    ("Item_Melody_SariaSong", [90, 205, 90]), ("Item_Melody_SunSong", [255, 215, 60]),
    ("Item_Melody_TimeSong", [80, 200, 235]), ("Item_Melody_StormSong", [110, 100, 235]),
    ("Item_Melody_ForestMinuet", [104, 172, 82]), ("Item_Melody_FireBolero", [200, 80, 72]),
    ("Item_Melody_WaterSerenade", [87, 120, 217]), ("Item_Melody_SpiritRequiem", [201, 126, 59]),
    ("Item_Melody_ShadowNocturne", [137, 89, 219]), ("Item_Melody_LightPrelude", [208, 172, 76]),
];

pub fn is_harp_song(actor: &str) -> bool { SONG_COLOURS.iter().any(|(a, _)| *a == actor) }
fn colour(actor: &str) -> Result<[u8; 3]> { SONG_COLOURS.iter().find(|(a, _)| *a == actor).map(|(_, c)| *c).ok_or_else(|| anyhow!("Not a shuffled song: {actor}")) }

pub fn project_of(actor: &str) -> Result<String> {
    colour(actor)?;
    Ok(format!("Item_Harp_{}", &actor["Item_Melody_".len()..]))
}
fn harp_model() -> String { format!("Model/{HARP_FMDB}.{HARP_FMDB}.bfres.zs") }

fn u16_at(d: &[u8], o: usize) -> usize { u16::from_le_bytes([d[o], d[o + 1]]) as usize }
fn u32_at(d: &[u8], o: usize) -> usize { u32::from_le_bytes(d[o..o + 4].try_into().unwrap()) as usize }
fn u64_at(d: &[u8], o: usize) -> u64 { u64::from_le_bytes(d[o..o + 8].try_into().unwrap()) }
fn pointer(d: &[u8], o: usize) -> Result<usize> {
    let v = u64_at(d, o) as usize;
    if !(0 < v && v < d.len()) { bail!("BFRES: pointer outside the file."); }
    Ok(v)
}
fn name_at(d: &[u8], o: usize) -> String { let n = u16_at(d, o); String::from_utf8_lossy(&d[o + 2..o + 2 + n]).into_owned() }
fn check(d: &[u8], o: usize, magic: &[u8]) -> Result<()> {
    if &d[o..o + 4] != magic { bail!("BFRES: {} expected at {o:#x}.", String::from_utf8_lossy(magic)); }
    Ok(())
}

fn shader_keys(names: &[u8]) -> Result<BTreeMap<String, u64>> {
    check(names, 0, b"FRES")?;
    let (keys, dictionary) = (pointer(names, 0xb8)?, pointer(names, 0xc0)?);
    let mut out = BTreeMap::new();
    for i in 0..u32_at(names, dictionary + 4) {
        out.insert(name_at(names, pointer(names, dictionary + 0x20 + 16 * i)?), u64_at(names, keys + 8 * i));
    }
    Ok(out)
}

fn material_params(model: &[u8]) -> Result<BTreeMap<String, BTreeMap<u64, (u16, usize)>>> {
    check(model, 0, b"FRES")?;
    let mut result = BTreeMap::new();
    let models = pointer(model, 0x28)?;
    for m in 0..u16_at(model, 0xdc) {
        let fmdl = models + 0x78 * m;
        check(model, fmdl, b"FMDL")?;
        let materials = pointer(model, fmdl + 0x38)?;
        for i in 0..u32_at(model, pointer(model, fmdl + 0x40)? + 4) {
            let fmat = materials + 0xb0 * i;
            check(model, fmat, b"FMAT")?;
            let assign = pointer(model, pointer(model, fmat + 0x10)?)?;
            let count = u16_at(model, assign + 0x4a);
            let mut params = BTreeMap::new();
            if count > 0 {
                let (array, values) = (pointer(model, assign + 0x20)?, pointer(model, fmat + 0x58)?);
                for p in 0..count {
                    let entry = array + 0x18 * p;
                    params.insert(u64_at(model, entry + 8), (u16_at(model, entry + 0x12) as u16, values + u16_at(model, entry + 0x10)));
                }
            }
            result.insert(name_at(model, pointer(model, fmat + 8)?), params);
        }
    }
    Ok(result)
}

fn linear(rgb: [u8; 3]) -> [f64; 3] {
    let ch: Vec<f64> = rgb.iter().map(|&c| { let x = c as f64 / 255.0; if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } }).collect();
    let top = ch.iter().cloned().fold(f64::MIN, f64::max);
    if top <= 0.0 { [1.0; 3] } else { [ch[0] / top, ch[1] / top, ch[2] / top] }
}

fn tinted_harp(model: &[u8], keys: &BTreeMap<String, u64>, rgb: [u8; 3]) -> Result<Vec<u8>> {
    let all = material_params(model)?;
    let params = all.get(MATERIAL).ok_or_else(|| anyhow!("Harp material not found: {MATERIAL}"))?;
    let mut out = model.to_vec();
    let c = linear(rgb);
    for i in 0..6 {
        let name = format!("ns_param_color{i}");
        let Some(&(kind, offset)) = keys.get(&name).and_then(|k| params.get(k)) else { bail!("Harp colour parameter not found: {name}") };
        if kind != FLOAT4 { bail!("Harp colour parameter is not a float4: {name}"); }
        let f = |o: usize| f32::from_le_bytes(out[o..o + 4].try_into().unwrap());
        if (f(offset), f(offset + 4), f(offset + 8)) != (1.0, 1.0, 1.0) { bail!("Harp colour parameter is not white: {name}"); }
        for (j, v) in c.iter().enumerate() { out[offset + 4 * j..offset + 4 * j + 4].copy_from_slice(&(*v as f32).to_le_bytes()); }
    }
    Ok(out)
}

fn repoint_pack(pack: &[u8], actor: &str) -> Result<Vec<u8>> {
    let mut files = byml::sarc(pack)?;
    let path = format!("Component/ModelInfo/{actor}.engine__component__ModelInfo.bgyml");
    let mut document = byml::load(get(&files, &path).ok_or_else(|| anyhow!("Song model info not found: {actor}"))?)?;
    let keys: std::collections::BTreeSet<String> = document.root.as_map().map(|m| m.iter().map(|(k, _)| k.clone()).collect()).unwrap_or_default();
    if keys != ["FmdbName", "ModelProjectName"].iter().map(|s| s.to_string()).collect() { bail!("Unexpected song model info: {actor}"); }
    document.root.set("FmdbName", Node::str(HARP_FMDB));
    document.root.set("ModelProjectName", Node::str(&project_of(actor)?));
    put(&mut files, &path, byml::dump(&document));
    Ok(byml::build_sarc(&files, 8))
}

pub fn build_files(read_raw: ReadRaw, actors: &[String]) -> Result<(Files, NewFiles)> {
    let keys = shader_keys(&read_raw(SHADER_NAMES)?)?;
    let harp = read_raw(&harp_model())?;
    let (mut modified, mut new) = (Files::new(), NewFiles::new());
    let mut sorted = actors.to_vec();
    sorted.sort();
    for actor in &sorted {
        new.insert(format!("Model/{}.{HARP_FMDB}.bfres.zs", project_of(actor)?), (tinted_harp(&harp, &keys, colour(actor)?)?, harp_model()));
        let pack = format!("Pack/Actor/{actor}.pack.zs");
        modified.insert(pack.clone(), repoint_pack(&read_raw(&pack)?, actor)?);
    }
    let mut table = byml::load(&read_raw(ACTOR_INFO)?)?;
    let rows = table.root.as_arr_mut().ok_or_else(|| anyhow!("rows"))?;
    let id = |r: &Node| r.get("__RowId").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let harp_row = rows.iter().rev().find(|r| id(r) == HARP_ACTOR).cloned().filter(|h| h.get("FmdbName").and_then(|v| v.as_str()) == Some(HARP_FMDB))
        .ok_or_else(|| anyhow!("Harp ActorInfo row not found."))?;
    for actor in &sorted {
        let pos = rows.iter().rposition(|r| id(r) == *actor).ok_or_else(|| anyhow!("Song ActorInfo row not found: {actor}"))?;
        for key in ["FmdbName", "ModelAabbMax", "ModelAabbMin"] { rows[pos].set(key, harp_row.get(key).cloned().unwrap_or(Node::Null)); }
        rows[pos].set("ModelProjectName", Node::str(&project_of(actor)?));
    }
    modified.insert(ACTOR_INFO.into(), byml::dump(&table));
    Ok((modified, new))
}
