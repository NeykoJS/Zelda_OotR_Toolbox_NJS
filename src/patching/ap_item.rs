//! Archipelago item: items of other players shown as a golden medallion with the Archipelago
//! logo, each with its own pouch actor and get-item texts (patching/ap_item.py).
use super::item_build::{build_item_files, Files, ItemSpec, NewFiles, ReadRaw};
use crate::catalog::ap_items::ap_actor;

use crate::formats::byml::{self, Node};
use crate::game::item_packs::{dump_root, map};
use anyhow::{anyhow, bail, Result};
use std::collections::{BTreeMap, HashMap};

const MODEL_ACTOR: &str = "Item_Medal_Fire";
const MODEL_FILE: &str = "Model/Item_Medal_Fire.Item_Medal_Fire.bfres.zs";
const PROJECT: &str = "Item_Medal_Arch";
const NEW_MODEL_FILE: &str = "Model/Item_Medal_Arch.Item_Medal_Fire.bfres.zs";
const OLD_TEX: &str = "Mt_Item_Medal_Fire";
const NEW_TEX: &str = "Mt_Item_Medal_Arch";
const HIDDEN_SHAPES: [&str; 3] = ["Glass_Back__Mt_Medal_Glass_Back", "Glass__Mt_Medal_Glass", "Glaze__Mt_Medal_Glaze"];
const RELIEF: (&str, f64, f64) = ("Medal_Base__Mt_Item_Medal_Fire", 0.0095, 0.105);
const REPLACED: [&str; 6] = ["Alb", "AO", "Emc", "Mtl", "Nrm", "Rgh"];
const SPIN_TEMPLATE: &str = "Item_Wallet_Medium";
const SPIN_AS: &str = "?AS/Item_Common.root.asb";
const SPIN_ANIMATION: &str = "Item_Common_Animation";
const SHEET: u32 = 576;
const FACES: [(f64, f64); 2] = [(153.0, 152.0), (377.0, 375.0)];
const FACE_RADIUS: f64 = 134.0;
const RIM: f64 = 0.86;
type Rgb = (i64, i64, i64);
const CREAM: Rgb = (246, 239, 222);
const GOLD: Rgb = (214, 168, 74);
const GOLD_DARK: Rgb = (150, 104, 38);
const LOGO_CIRCLES: [((f64, f64), Rgb); 6] = [((255.5, 102.0), (201, 118, 130)), ((110.0, 183.0), (238, 227, 145)), ((400.5, 183.0), (117, 194, 117)),
    ((111.0, 325.0), (118, 126, 189)), ((400.0, 325.0), (202, 148, 194)), ((255.5, 410.0), (217, 160, 125))];
const LOGO_RADIUS: f64 = 100.0;
const LOGO_HALO: f64 = 125.0;
const BC1: u32 = 0x1a;
const BC4: u32 = 0x1d;

pub fn ap_messages(item: &str, player: &str, language: &str) -> Vec<(&'static str, String)> {
    if language.ends_with("fr") {
        return vec![("Name", format!("{item} ({player})")), ("Caption", format!("Objet Archipelago de {player}.")),
            ("GetMessage", format!("Vous avez trouvé « {item} » pour {player} !")), ("GetCaption", "Il sera envoyé dans son monde.".into())];
    }
    vec![("Name", format!("{item} ({player})")), ("Caption", format!("Archipelago item of {player}.")),
        ("GetMessage", format!("You found \"{item}\" for {player}!")), ("GetCaption", "It will be sent to their world.".into())]
}

// The soul event names of the Python cut a fixed "Item_Soul_" length off the actor name.
fn soul_event_name(actor: &str) -> String { format!("RandoSoul_{}.event.root", &actor["Item_Soul_".len().min(actor.len())..]) }
fn soul_event_member(actor: &str) -> String { format!("AI/{}.ainb", soul_event_name(actor)) }
fn soul_event_ain(actor: &str) -> String { format!("Work/AI/Root/Event/{}.ain", soul_event_name(actor)) }

// ------------------------------------------------------------------ drawing
fn logo_colour(x: f64, y: f64) -> Option<Rgb> {
    let mut colour = None;
    for ((cx, cy), fill) in LOGO_CIRCLES {
        let d = (x - cx).powi(2) + (y - cy).powi(2);
        if d <= LOGO_RADIUS * LOGO_RADIUS { colour = Some(fill); } else if d <= LOGO_HALO * LOGO_HALO { colour = None; }
    }
    colour
}

fn face_colour(dx: f64, dy: f64) -> Option<Rgb> {
    let distance = (dx * dx + dy * dy).powf(0.5);
    if distance > FACE_RADIUS { return None; }
    let inner = FACE_RADIUS * RIM;
    if distance > inner { return Some(GOLD); }
    if distance > inner - 3.0 { return Some(GOLD_DARK); }
    let scale = 512.0 / (2.0 * inner * 0.94);
    Some(logo_colour(256.0 + dx * scale, 256.0 + dy * scale).unwrap_or(CREAM))
}

fn sheet_colour(x: f64, y: f64) -> Rgb {
    for (cx, cy) in FACES { if let Some(c) = face_colour(x - cx, y - cy) { return c; } }
    GOLD
}

fn on_logo(x: f64, y: f64) -> bool {
    let inner = FACE_RADIUS * RIM;
    FACES.iter().any(|(cx, cy)| (x - cx).powi(2) + (y - cy).powi(2) <= inner * inner)
}

// ------------------------------------------------------------------ block encodings
fn void_extent(rgba: [u16; 4]) -> Vec<u8> {
    let mut out = hex::decode("fcfdffffffffffff").unwrap();
    for c in rgba { out.extend_from_slice(&(c * 257).to_le_bytes()); }
    out
}
fn bc4_constant(v: u8) -> Vec<u8> { let mut o = vec![v, v]; o.extend_from_slice(&[0; 6]); o }
fn rgb565(c: Rgb) -> u32 { (((c.0 * 31 + 127) / 255) << 11 | ((c.1 * 63 + 127) / 255) << 5 | ((c.2 * 31 + 127) / 255)) as u32 }
fn expand565(v: u32) -> Rgb {
    let (r, g, b) = ((v >> 11) as i64, ((v >> 5) & 63) as i64, (v & 31) as i64);
    ((r * 255 + 15) / 31, (g * 255 + 31) / 63, (b * 255 + 15) / 31)
}
fn dist2(a: Rgb, b: Rgb) -> i64 { (a.0 - b.0).pow(2) + (a.1 - b.1).pow(2) + (a.2 - b.2).pow(2) }

fn bc1_block(texels: &[Rgb]) -> Vec<u8> {
    let mut distinct: Vec<Rgb> = texels.to_vec();
    distinct.sort();
    distinct.dedup();
    let (a, b) = if distinct.len() == 1 { (distinct[0], distinct[0]) } else {
        let mut best = (distinct[0], distinct[1]);
        let mut best_d = -1;
        for i in 0..distinct.len() { for j in i + 1..distinct.len() {
            let d = dist2(distinct[i], distinct[j]);
            if d > best_d { best_d = d; best = (distinct[i], distinct[j]); }
        } }
        best
    };
    let (mut c0, mut c1) = (rgb565(a), rgb565(b));
    if c0 < c1 { std::mem::swap(&mut c0, &mut c1); }
    let mut out = vec![];
    out.extend_from_slice(&(c0 as u16).to_le_bytes());
    out.extend_from_slice(&(c1 as u16).to_le_bytes());
    if c0 == c1 { out.extend_from_slice(&0u32.to_le_bytes()); return out; }
    let (e0, e1) = (expand565(c0), expand565(c1));
    let palette = [e0, e1, ((2 * e0.0 + e1.0) / 3, (2 * e0.1 + e1.1) / 3, (2 * e0.2 + e1.2) / 3), ((e0.0 + 2 * e1.0) / 3, (e0.1 + 2 * e1.1) / 3, (e0.2 + 2 * e1.2) / 3)];
    let mut indices: u32 = 0;
    for (index, t) in texels.iter().enumerate() {
        let mut best = 0;
        for i in 1..4 { if dist2(palette[i], *t) < dist2(palette[best], *t) { best = i; } }
        indices |= (best as u32) << (2 * index);
    }
    out.extend_from_slice(&indices.to_le_bytes());
    out
}

// ------------------------------------------------------------------ BNTX
fn u16at(d: &[u8], at: usize) -> u16 { u16::from_le_bytes(d[at..at + 2].try_into().unwrap()) }
fn u32at(d: &[u8], at: usize) -> u32 { u32::from_le_bytes(d[at..at + 4].try_into().unwrap()) }
fn u64at(d: &[u8], at: usize) -> u64 { u64::from_le_bytes(d[at..at + 8].try_into().unwrap()) }

fn block_address(x: usize, y: usize, gob_height: usize, width_gobs: usize, bpe: usize) -> usize {
    let xb = x * bpe;
    let gob_row = (y / (8 * gob_height)) * 512 * gob_height * width_gobs + ((y % (8 * gob_height)) / 8) * 512;
    gob_row + (xb / 64) * 512 * gob_height + (xb & 15) + (y & 1) * 16 + ((y >> 1) & 1) * 32 + ((xb >> 4) & 1) * 64 + ((y >> 2) & 1) * 128 + ((xb >> 5) & 1) * 256
}

struct BntxInfo { format: u32, width: u32, height: u32, gob_height: u32, start: usize, size: usize, levels: Vec<usize> }

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> { hay.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|p| p + from) }

fn bntx_info(d: &[u8]) -> Result<BntxInfo> {
    if !d.starts_with(b"BNTX") { bail!("Not a BNTX texture."); }
    let at = find(d, b"BRTI", 0).ok_or_else(|| anyhow!("Expected exactly one texture in the BNTX."))?;
    if find(d, b"BRTI", at + 4).is_some() { bail!("Expected exactly one texture in the BNTX."); }
    let tile_mode = u16at(d, at + 0x12);
    let mip_count = u16at(d, at + 0x16) as usize;
    let fmt = u32at(d, at + 0x1c);
    let (width, height) = (u32at(d, at + 0x24), u32at(d, at + 0x28));
    let layout = u32at(d, at + 0x34);
    let size = u32at(d, at + 0x50) as usize;
    let mips = u64at(d, at + 0x70) as usize;
    let levels: Vec<usize> = (0..mip_count).map(|l| u64at(d, mips + 8 * l) as usize).collect();
    if tile_mode != 0 { bail!("Linear BNTX layout not supported."); }
    Ok(BntxInfo { format: fmt >> 8, width, height, gob_height: 1 << (layout & 7), start: levels[0], size, levels })
}

fn footprint(fmt: u32) -> Result<(usize, usize, usize)> {
    let astc: &[(u32, (usize, usize))] = &[(0x2d, (4, 4)), (0x2e, (5, 4)), (0x2f, (5, 5)), (0x30, (6, 5)), (0x31, (6, 6)), (0x32, (8, 5)), (0x33, (8, 6)),
        (0x34, (8, 8)), (0x35, (10, 5)), (0x36, (10, 6)), (0x37, (10, 8)), (0x38, (10, 10)), (0x39, (12, 10)), (0x3a, (12, 12))];
    if let Some((_, (w, h))) = astc.iter().find(|(f, _)| *f == fmt) { return Ok((*w, *h, 16)); }
    if fmt == BC1 || fmt == BC4 { return Ok((4, 4, 8)); }
    bail!("Unsupported texture format {fmt:#x}.")
}

fn paint_bntx(data: &[u8], block: &dyn Fn(f64, f64, f64, f64, usize) -> Vec<u8>) -> Result<(Vec<u8>, usize)> {
    let info = bntx_info(data)?;
    let (bw, bh, bpe) = footprint(info.format)?;
    if info.gob_height != 1 { bail!("Unsupported texture layout (GOB height above 1)."); }
    let mut out = data.to_vec();
    let mut painted = 0;
    let end = info.start + info.size;
    for (level, start) in info.levels.iter().enumerate() {
        let width = (info.width >> level).max(1) as usize;
        let height = (info.height >> level).max(1) as usize;
        let (wb, hb) = (width.div_ceil(bw), height.div_ceil(bh));
        let width_gobs = (wb * bpe).div_ceil(64);
        let scale = 1usize << level;
        for y in 0..hb { for x in 0..wb {
            let encoded = block((x * bw * scale) as f64, (y * bh * scale) as f64, (bw * scale) as f64, (bh * scale) as f64, scale);
            if encoded.len() != bpe { bail!("Encoded block of the wrong size."); }
            let address = start + block_address(x, y, 1, width_gobs, bpe);
            if address + bpe > end { bail!("Texture block outside the image data."); }
            out[address..address + bpe].copy_from_slice(&encoded);
            painted += 1;
        } }
    }
    Ok((out, painted))
}

fn fill_bntx(data: &[u8], encoded: &[u8]) -> Result<Vec<u8>> {
    let info = bntx_info(data)?;
    let (_, _, bpe) = footprint(info.format)?;
    if encoded.len() != bpe || info.start % bpe != 0 || info.size % bpe != 0 { bail!("Constant block does not match the texture."); }
    let mut out = data.to_vec();
    for i in 0..info.size / bpe { out[info.start + i * bpe..info.start + (i + 1) * bpe].copy_from_slice(encoded); }
    Ok(out)
}

fn rename(data: &[u8], old: &str, new: &str) -> Result<Vec<u8>> {
    let (o, n) = (old.as_bytes(), new.as_bytes());
    if o.len() != n.len() { bail!("Renamed resources must keep their name length."); }
    let mut out = data.to_vec();
    let mut count = 0;
    let mut at = 0;
    while let Some(p) = find(&out, o, at) { out[p..p + o.len()].copy_from_slice(n); count += 1; at = p + o.len(); }
    if count == 0 { bail!("Name not found: {old}"); }
    Ok(out)
}

/// Python's round(): half to even.
fn py_round(v: f64) -> i64 {
    let f = v.floor();
    let diff = v - f;
    if diff > 0.5 { f as i64 + 1 } else if diff < 0.5 { f as i64 } else if (f as i64) % 2 == 0 { f as i64 } else { f as i64 + 1 }
}

fn albedo_block(x0: f64, y0: f64, width: f64, _h: f64, scale: usize) -> Vec<u8> {
    let step = width / 4.0;
    let samples = if scale == 1 { 2 } else { 1 };
    let mut texels = vec![];
    for j in 0..4 { for i in 0..4 {
        let mut colours = vec![];
        for a in 0..samples { for b in 0..samples {
            colours.push(sheet_colour(x0 + (i as f64 + (a as f64 + 0.5) / samples as f64) * step, y0 + (j as f64 + (b as f64 + 0.5) / samples as f64) * step));
        } }
        let n = colours.len() as f64;
        let avg = |k: usize| py_round(colours.iter().map(|c| [c.0, c.1, c.2][k]).sum::<i64>() as f64 / n);
        texels.push((avg(0), avg(1), avg(2)));
    } }
    bc1_block(&texels)
}

fn metal_block(x0: f64, y0: f64, width: f64, height: f64, _s: usize) -> Vec<u8> {
    bc4_constant(if on_logo(x0 + width / 2.0, y0 + height / 2.0) { 0 } else { 255 })
}

// ------------------------------------------------------------------ BFRES
struct Shape { positions: Vec<usize>, meshes: Vec<Vec<usize>> }

fn shapes(d: &[u8]) -> Result<BTreeMap<String, Shape>> {
    if !d.starts_with(b"FRES    ") { bail!("Not a BFRES model."); }
    let rlt = u32at(d, 0x18) as usize;
    if &d[rlt..rlt + 4] != b"_RLT" { bail!("BFRES relocation table not found."); }
    let buffers = u32at(d, rlt + 16 + 24 + 8) as usize;
    let string = |off: usize| -> String { let l = u16at(d, off) as usize; String::from_utf8_lossy(&d[off + 2..off + 2 + l]).into_owned() };
    let mut out = BTreeMap::new();
    let mut at = find(d, b"FSHP", 0);
    while let Some(a) = at.filter(|a| *a < rlt) {
        let name = string(u64at(d, a + 8) as usize);
        let fvtx = u64at(d, a + 0x10) as usize;
        if &d[fvtx..fvtx + 4] != b"FVTX" || d[fvtx + 0x4d] != 1 { bail!("Unexpected vertex buffer for {name}"); }
        let attributes = u64at(d, fvtx + 8) as usize;
        let mut position = None;
        let mut offset = 0usize;
        for index in 0..d[fvtx + 0x4c] as usize {
            let entry = attributes + index * 16;
            if string(u64at(d, entry) as usize) == "_p0" { position = Some(u16at(d, entry + 8)); offset = u16at(d, entry + 12) as usize; }
        }
        if position != Some(0x1505) { bail!("Unexpected position format for {name}"); }
        let stride = u32at(d, u64at(d, fvtx + 0x38) as usize) as usize;
        let first = buffers + u32at(d, fvtx + 0x48) as usize;
        let count = u32at(d, fvtx + 0x50) as usize;
        let mesh_array = u64at(d, a + 0x18) as usize;
        let mut meshes = vec![];
        for level in 0..d[a + 0x5b] as usize {
            let mesh = mesh_array + level * 0x38;
            let (start, primitive, kind, total, base) = (u32at(d, mesh + 0x20) as usize, u32at(d, mesh + 0x24), u32at(d, mesh + 0x28), u32at(d, mesh + 0x2c) as usize, u32at(d, mesh + 0x30) as usize);
            if primitive != 3 || kind != 1 { bail!("Unexpected index buffer for {name}"); }
            let indices: Vec<usize> = (0..total).map(|i| u16at(d, buffers + start + 2 * i) as usize).collect();
            if indices.iter().max().copied().unwrap_or(0) + base >= count { bail!("Index out of range for {name}"); }
            meshes.push(indices.into_iter().map(|i| i + base).collect());
        }
        out.insert(name, Shape { positions: (0..count).map(|v| first + v * stride + offset).collect(), meshes });
        at = find(d, b"FSHP", a + 4);
    }
    Ok(out)
}

fn hide_shapes(model: &[u8]) -> Result<Vec<u8>> {
    let mut data = model.to_vec();
    let s = shapes(&data)?;
    let mut missing: Vec<&str> = HIDDEN_SHAPES.iter().copied().filter(|n| !s.contains_key(*n)).collect();
    missing.sort();
    if !missing.is_empty() { bail!("Shapes not found in the model: {}", missing.join(", ")); }
    for name in HIDDEN_SHAPES { for &a in &s[name].positions { data[a..a + 6].fill(0); } }
    Ok(data)
}

fn f16(bits: u16) -> f64 {
    let sign = if bits >> 15 == 1 { -1.0 } else { 1.0 };
    let exp = ((bits >> 10) & 0x1f) as i32;
    let frac = (bits & 0x3ff) as f64;
    if exp == 0 { sign * frac * 2f64.powi(-24) } else if exp == 31 { if frac == 0.0 { sign * f64::INFINITY } else { f64::NAN } } else { sign * (1.0 + frac / 1024.0) * 2f64.powi(exp - 15) }
}

fn relief_islands(model: &[u8]) -> Result<Vec<Vec<usize>>> {
    let (shape, face, radius) = RELIEF;
    let s = shapes(model)?;
    let sh = s.get(shape).ok_or_else(|| anyhow!("Shape not found in the model: {shape}"))?;
    let points: Vec<[f64; 3]> = sh.positions.iter().map(|&a| [f16(u16at(model, a)), f16(u16at(model, a + 2)), f16(u16at(model, a + 4))]).collect();
    let mut parent: Vec<usize> = (0..points.len()).collect();
    fn root(p: &mut [usize], mut v: usize) -> usize { while p[v] != v { p[v] = p[p[v]]; v = p[v]; } v }
    fn join(p: &mut [usize], a: usize, b: usize) { let (a, b) = (root(p, a), root(p, b)); if a != b { p[a] = b; } }
    for indices in &sh.meshes {
        let mut t = 0;
        while t + 2 < indices.len() { join(&mut parent, indices[t], indices[t + 1]); join(&mut parent, indices[t], indices[t + 2]); t += 3; }
    }
    let key = |p: &[f64; 3]| -> [u64; 3] { [p[0], p[1], p[2]].map(|v| if v == 0.0 { 0 } else { v.to_bits() }) };
    let mut seen: HashMap<[u64; 3], usize> = HashMap::new();
    for (v, p) in points.iter().enumerate() {
        let first = *seen.entry(key(p)).or_insert(v);
        join(&mut parent, v, first);
    }
    let mut pieces: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for v in 0..points.len() { let r = root(&mut parent, v); pieces.entry(r).or_default().push(v); }
    Ok(pieces.into_values().filter(|piece| piece.len() > 3 && piece.iter().all(|&v| points[v][2] >= face && points[v][0].powi(2) + points[v][1].powi(2) < radius * radius)).collect())
}

fn remove_relief(model: &[u8]) -> Result<Vec<u8>> {
    let mut data = model.to_vec();
    let islands = relief_islands(&data)?;
    if islands.is_empty() { bail!("No relief found on {}", RELIEF.0); }
    let addresses = shapes(&data)?.remove(RELIEF.0).unwrap().positions;
    for piece in islands { for v in piece { data[addresses[v]..addresses[v] + 6].fill(0); } }
    Ok(data)
}

fn build_model_files(read_raw: ReadRaw) -> Result<NewFiles> {
    let mut files = NewFiles::new();
    for suffix in REPLACED {
        let source = if suffix == "Alb" { "Tex/Mt_Upper_Enemy_Poe_Alb.bntx.zs".to_string() } else { format!("Tex/{OLD_TEX}_{suffix}.bntx.zs") };
        let old_name = &source["Tex/".len()..source.len() - ".bntx.zs".len()];
        let raw = rename(&read_raw(&source)?, old_name, &format!("{NEW_TEX}_{suffix}"))?;
        let info = bntx_info(&raw)?;
        let (raw, painted) = match suffix {
            "Alb" => {
                if (info.format, info.width, info.height) != (BC1, SHEET, SHEET) { bail!("Unexpected albedo container for the Archipelago medallion."); }
                paint_bntx(&raw, &albedo_block)?
            }
            "Mtl" => {
                if (info.format, info.width) != (BC4, SHEET) { bail!("Unexpected metalness texture for the Archipelago medallion."); }
                paint_bntx(&raw, &metal_block)?
            }
            _ => {
                let value = match suffix { "AO" => bc4_constant(255), "Rgh" => bc4_constant(96), "Emc" => void_extent([0, 0, 0, 255]), _ => void_extent([128, 128, 128, 128]) };
                (fill_bntx(&raw, &value)?, 1)
            }
        };
        if painted == 0 { bail!("Archipelago texture left unchanged: {suffix}"); }
        files.insert(format!("Tex/{NEW_TEX}_{suffix}.bntx.zs"), (raw, source.clone()));
    }
    let mut model = remove_relief(&hide_shapes(&read_raw(MODEL_FILE)?)?)?;
    for suffix in REPLACED {
        let name = format!("{OLD_TEX}_{suffix}");
        let count = model.windows(name.len()).filter(|w| *w == name.as_bytes()).count();
        if count != 1 { bail!("Unexpected medallion model: {name}"); }
        model = rename(&model, &name, &format!("{NEW_TEX}_{suffix}"))?;
    }
    files.insert(NEW_MODEL_FILE.into(), (model, MODEL_FILE.into()));
    Ok(files)
}

fn spin_parts(read_raw: ReadRaw) -> Result<(Vec<(String, Vec<u8>)>, Vec<(String, Node)>, Vec<(String, Node)>)> {
    let pack = byml::sarc(&read_raw(&format!("Pack/Actor/{SPIN_TEMPLATE}.pack.zs"))?)?;
    let as_info = "Component/ASInfo/Item_GetDemo.engine__component__ASInfo.bgyml";
    let raw = pack.iter().find(|(p, _)| p == as_info).map(|(_, b)| b.clone()).ok_or_else(|| anyhow!("Get-item animation settings not found."))?;
    let animation = "Component/AnimationParam/Item_AP_Spin.engine__component__AnimationParam.bgyml";
    let resources = || Node::Arr(vec![map(vec![("ModelProjectName", Node::str(SPIN_ANIMATION))])]);
    let files = vec![(as_info.to_string(), raw), (animation.to_string(), dump_root(map(vec![("AnimationResources", resources())])))];
    let components = vec![("ASRef".to_string(), Node::str(SPIN_AS)), ("ASInfoRef".to_string(), Node::str(&format!("?{as_info}"))),
        ("AnimationRef".to_string(), Node::str(&format!("?{animation}")))];
    Ok((files, components, vec![("AnimationResources".to_string(), resources())]))
}

/// (modified, new) resources for these foreign items: {planner item: (item name, player)}.
pub fn build_ap_files(read_raw: ReadRaw, items: &BTreeMap<String, (String, String)>, messages: &[String]) -> Result<(Files, NewFiles)> {
    let (spin_files, spin_components, spin_info) = spin_parts(read_raw)?;
    let mut specs = vec![];
    for (item, (name, player)) in items {
        let actor = ap_actor(item);
        let (n, p) = (name.clone(), player.clone());
        specs.push(ItemSpec { actor: actor.clone(), model: MODEL_ACTOR.into(), event_name: soul_event_name(&actor), event_member: soul_event_member(&actor),
            event_ain: soul_event_ain(&actor), texts: Box::new(move |lang| ap_messages(&n, &p, lang)),
            model_info: vec![("FmdbName".into(), Node::str("Item_Medal_Fire")), ("ModelProjectName".into(), Node::str(PROJECT))],
            files: spin_files.clone(), components: spin_components.clone(), actor_info: spin_info.clone() });
    }
    let (modified, mut new) = build_item_files(read_raw, specs, messages)?;
    new.extend(build_model_files(read_raw)?);
    Ok((modified, new))
}
