//! Badge under the title logo: RANDOMIZER with two triforces (patching/title_badge.py), or
//! ARCHIPELAGO with its logo on a seed made from a patch. Both pictures have the same size, so
//! they cover the same checked blocks. Drawn by tools/title_badge/make_archipelago_badge.py.
use anyhow::{bail, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::Read;

pub const TITLE_BNTX: &str = "UI/Layout2Archive/Title.Product.100.Nin_Ounce_NVN2.bntx.zs";
pub const COMMON_BNTX: &str = "UI/Layout2Archive/Common.Product.100.Nin_Ounce_NVN2.bntx.zs";
/// The title screen's logo alone. The main menu (Continue, New game) draws the copy of COMMON_BNTX, but that archive also
/// holds the button icons Longshot redraws for the player's controller (ocarina notes, Talk): a mod's copy of it leaves
/// the Switch's buttons on every pad. Seeds until 1.3.0 have one: randomizer/repair.rs takes it out. `menu_logo` gives the menu its badge.
pub const BADGE_FILES: [&str; 1] = [TITLE_BNTX];
const LOGO: &str = "Logo_USEU_00";
const ASTC_4X4_SRGB: u32 = 0x2D06;
const BLOCK: usize = 16;
const CENTER_X: usize = 1128;
const TOP_Y: usize = 1024;
const AREA_SHA256: &str = "ad5593cd51cb089caf830424301c036d7e4755f95eb4183c7823dcc5b157b553";
const BLOCK_MODE: u128 = 0b00001000010;
const CEM_RGBA_DIRECT: u128 = 12;
const WEIGHT_LEVELS: [f64; 4] = [0.0, 21.0, 43.0, 64.0];
static BADGE: &[u8] = include_bytes!("../../assets/title_badge.rgba.zlib");
static BADGE_AP: &[u8] = include_bytes!("../../assets/title_badge_ap.rgba.zlib");

fn badge_image(archipelago: bool) -> Result<(usize, usize, Vec<u8>)> {
    let mut raw = Vec::new();
    flate2::read::ZlibDecoder::new(if archipelago { BADGE_AP } else { BADGE }).read_to_end(&mut raw)?;
    let w = u16::from_le_bytes([raw[0], raw[1]]) as usize;
    let h = u16::from_le_bytes([raw[2], raw[3]]) as usize;
    if w % 4 != 0 || h % 4 != 0 || raw.len() != 4 + w * h * 4 { bail!("Unexpected title badge image."); }
    Ok((w, h, raw[4..].to_vec()))
}

fn bits(value: u128, at: u32, count: u32, word: u128) -> u128 { word | ((value & ((1u128 << count) - 1)) << at) }

pub fn encode_block(texels: &[[i64; 4]]) -> [u8; 16] {
    let mut best = -1i64;
    let mut pair = (texels[0], texels[0]);
    for (i, a) in texels.iter().enumerate() {
        for b in &texels[i + 1..] {
            let d: i64 = (0..4).map(|k| (a[k] - b[k]).pow(2)).sum();
            if d > best { best = d; pair = (*a, *b); }
        }
    }
    let (mut e0, mut e1) = pair;
    if e1[..3].iter().sum::<i64>() < e0[..3].iter().sum::<i64>() { std::mem::swap(&mut e0, &mut e1); }
    let axis: Vec<i64> = (0..4).map(|k| e1[k] - e0[k]).collect();
    let length: i64 = axis.iter().map(|v| v * v).sum();
    let mut weights = Vec::new();
    for t in texels {
        if length == 0 { weights.push(0u32); continue; }
        let dot: i64 = (0..4).map(|k| (t[k] - e0[k]) * axis[k]).sum();
        let tt = dot as f64 / length as f64 * 64.0;
        let mut q = 0;
        for c in 1..4 { if (WEIGHT_LEVELS[c] - tt).abs() < (WEIGHT_LEVELS[q] - tt).abs() { q = c; } }
        weights.push(q as u32);
    }
    let mut word = BLOCK_MODE;
    word = bits(0, 11, 2, word);
    word = bits(CEM_RGBA_DIRECT, 13, 4, word);
    let values = [e0[0], e1[0], e0[1], e1[1], e0[2], e1[2], e0[3], e1[3]];
    for (i, v) in values.iter().enumerate() { word = bits(*v as u128, 17 + 8 * i as u32, 8, word); }
    let mut stream: u32 = 0;
    for (i, w) in weights.iter().enumerate() { stream |= w << (2 * i); }
    word |= (stream.reverse_bits() as u128) << 96;
    word.to_le_bytes()
}

fn encode_blocks(w: usize, h: usize, rgba: &[u8]) -> BTreeMap<(usize, usize), [u8; 16]> {
    let mut blocks = BTreeMap::new();
    for row in 0..h / 4 {
        for col in 0..w / 4 {
            let mut texels = Vec::new();
            for y in 0..4 {
                let at = ((row * 4 + y) * w + col * 4) * 4;
                for x in 0..4 { let p = &rgba[at + 4 * x..at + 4 * x + 4]; texels.push([p[0] as i64, p[1] as i64, p[2] as i64, p[3] as i64]); }
            }
            if texels.iter().any(|t| t[3] != 0) { blocks.insert((col, row), encode_block(&texels)); }
        }
    }
    blocks
}

fn u16_at(r: &[u8], o: usize) -> usize { u16::from_le_bytes([r[o], r[o + 1]]) as usize }
fn u32_at(r: &[u8], o: usize) -> u32 { u32::from_le_bytes(r[o..o + 4].try_into().unwrap()) }
fn i64_at(r: &[u8], o: usize) -> usize { i64::from_le_bytes(r[o..o + 8].try_into().unwrap()) as usize }

/// (name, format, width, height, block height log2, data offset, data size).
fn textures(raw: &[u8]) -> Result<Vec<(String, u32, u32, u32, u32, usize, usize)>> {
    if raw.len() < 0x30 || &raw[..4] != b"BNTX" { bail!("Not a BNTX texture archive."); }
    let count = u32_at(raw, 0x24) as usize;
    let info = i64_at(raw, 0x28);
    let mut out = Vec::new();
    for index in 0..count {
        let brti = i64_at(raw, info + 8 * index);
        if &raw[brti..brti + 4] != b"BRTI" { bail!("Unexpected BNTX texture header."); }
        let fmt = u32_at(raw, brti + 0x1C);
        let (w, h) = (u32_at(raw, brti + 0x24), u32_at(raw, brti + 0x28));
        let bh = u32_at(raw, brti + 0x34);
        let size = u32_at(raw, brti + 0x50) as usize;
        let name_at = i64_at(raw, brti + 0x60);
        let mips_at = i64_at(raw, brti + 0x70);
        let len = u16_at(raw, name_at);
        let name = String::from_utf8_lossy(&raw[name_at + 2..name_at + 2 + len]).to_string();
        out.push((name, fmt, w, h, bh, i64_at(raw, mips_at), size));
    }
    Ok(out)
}

pub fn block_address(x: usize, y: usize, gob_height: usize, width_gobs: usize, bpe: usize) -> usize {
    let xb = x * bpe;
    let gob_row = (y / (8 * gob_height)) * 512 * gob_height * width_gobs + ((y % (8 * gob_height)) / 8) * 512;
    gob_row + (xb / 64) * 512 * gob_height + (xb & 15) + (y & 1) * 16 + ((y >> 1) & 1) * 32
        + ((xb >> 4) & 1) * 64 + ((y >> 2) & 1) * 128 + ((xb >> 5) & 1) * 256
}
fn block_offset(col: usize, row: usize, width_blocks: usize, block_height: u32) -> usize {
    let gobs_wide = (width_blocks * BLOCK + 63) / 64;
    block_address(col, row, 1 << block_height, gobs_wide, 16)
}

pub fn add_title_badge(raw: &[u8], archipelago: bool) -> Result<(Vec<u8>, Value)> { add_badge(raw, archipelago, AREA_SHA256) }

fn add_badge(raw: &[u8], archipelago: bool, expected: &str) -> Result<(Vec<u8>, Value)> {
    let (w, h, rgba) = badge_image(archipelago)?;
    let blocks = encode_blocks(w, h, &rgba);
    let mut data = raw.to_vec();
    for (name, fmt, tw, th, bh, start, size) in textures(raw)? {
        if name != LOGO { continue; }
        if fmt != ASTC_4X4_SRGB || (tw, th) != (1664, 1280) { bail!("{name}: unexpected texture format {fmt:#x} {tw}x{th}."); }
        let cols = ((tw + 3) / 4) as usize;
        let (left, top, aw, ah) = ((CENTER_X - w / 2) / 4, TOP_Y / 4, w / 4, h / 4);
        let mut digest = Sha256::new();
        for row in top..top + ah { for col in left..left + aw { let at = start + block_offset(col, row, cols, bh); digest.update(&raw[at..at + BLOCK]); } }
        if hex::encode(digest.finalize()) != expected { bail!("{name}: the area under the logo differs from the known game build."); }
        for ((col, row), block) in &blocks {
            let at = start + block_offset(left + col, top + row, cols, bh);
            if at + BLOCK > start + size { bail!("{name}: badge outside the texture."); }
            data[at..at + BLOCK].copy_from_slice(block);
        }
        return Ok((data, json!({"texture": name, "word": if archipelago { "ARCHIPELAGO" } else { "RANDOMIZER" }, "blocks": blocks.len(), "area": [left, top, aw, ah]})));
    }
    bail!("No title logo found.")
}

/// The main menu's copy of the logo, as Longshot's texture packs name it: this picture alone replaces it, and the button
/// icons of the same archive stay Longshot's.
const MENU_LOGO: &str = "textures/UI/Layout2Archive/Common.Product.100.Nin_Ounce_NVN2/Logo_USEU_00.png";
const TEXTURE_PERMISSION: &str = "permissions = [\"gfx.textures\"]\n";

/// Gives an installed seed the badge of the main menu, made on this PC from the title screen's logo it already holds.
/// False: nothing to do (not a seed of ours, or done before).
pub fn menu_logo(seed: &std::path::Path) -> Result<bool> {
    let (png, toml, title) = (seed.join(MENU_LOGO), seed.join("mod.toml"), seed.join("romfs").join(TITLE_BNTX));
    let Ok(text) = std::fs::read_to_string(&toml) else { return Ok(false) };
    let asked = text.lines().any(|l| l.trim_start().starts_with("permissions"));
    if (png.is_file() && asked) || !title.is_file() { return Ok(false); }
    if !crate::pyjson::read(&seed.join("manifest.json")).is_ok_and(|m| m["skips"]["title_badge"].get(TITLE_BNTX).is_some()) { return Ok(false); }
    if !png.is_file() {
        let image = logo_image(&zstd::stream::decode_all(&std::fs::read(&title)?[..])?)?;
        std::fs::create_dir_all(png.parent().unwrap())?;
        let tmp = png.with_extension("tmp");
        image.save_with_format(&tmp, image::ImageFormat::Png)?;
        std::fs::rename(&tmp, &png)?;
    }
    if !asked { std::fs::write(&toml, format!("{}\n{TEXTURE_PERMISSION}", text.trim_end()))?; }
    Ok(true)
}

fn logo_image(raw: &[u8]) -> Result<image::RgbaImage> {
    let Some((name, fmt, w, h, bh, start, size)) = textures(raw)?.into_iter().find(|t| t.0 == LOGO) else { bail!("No title logo found.") };
    if fmt != ASTC_4X4_SRGB || start + size > raw.len() { bail!("{name}: unexpected texture format {fmt:#x} {w}x{h}."); }
    let (cols, rows) = (w.div_ceil(4) as usize, h.div_ceil(4) as usize);
    let mut linear = Vec::with_capacity(cols * rows * BLOCK);
    for row in 0..rows {
        for col in 0..cols {
            let at = start + block_offset(col, row, cols, bh);
            linear.extend_from_slice(raw.get(at..at + BLOCK).ok_or_else(|| anyhow::anyhow!("{name}: incomplete texture."))?);
        }
    }
    let mut px = vec![0u32; (w * h) as usize];
    texture2ddecoder::decode_astc_4_4(&linear, w as usize, h as usize, &mut px).map_err(|e| anyhow::anyhow!("ASTC: {e}"))?;
    let rgba = px.iter().flat_map(|p| { let [b, g, r, a] = p.to_le_bytes(); [r, g, b, a] }).collect();
    image::RgbaImage::from_raw(w, h, rgba).ok_or_else(|| anyhow::anyhow!("{name}: unexpected size."))
}

#[cfg(test)]
mod tests {
    use super::*;
    const START: usize = 0x400;
    const BH: u32 = 4;

    /// A BNTX with one blank ASTC 1664x1280 logo.
    fn fake_bntx() -> Vec<u8> {
        let size = 320usize.div_ceil(128) * 128 * 104 * 64;
        let mut raw = vec![0u8; START + size];
        let mut put = |at: usize, b: &[u8]| raw[at..at + b.len()].copy_from_slice(b);
        put(0, b"BNTX");
        put(0x24, &1u32.to_le_bytes());
        put(0x28, &0x40i64.to_le_bytes());
        put(0x40, &0x100i64.to_le_bytes());
        put(0x100, b"BRTI");
        put(0x11C, &ASTC_4X4_SRGB.to_le_bytes());
        put(0x124, &1664u32.to_le_bytes());
        put(0x128, &1280u32.to_le_bytes());
        put(0x134, &BH.to_le_bytes());
        put(0x150, &(size as u32).to_le_bytes());
        put(0x160, &0x200i64.to_le_bytes());
        put(0x170, &0x240i64.to_le_bytes());
        put(0x200, &(LOGO.len() as u16).to_le_bytes());
        put(0x202, LOGO.as_bytes());
        put(0x240, &(START as i64).to_le_bytes());
        raw
    }

    /// The badge as the game reads it back, with an independent ASTC decoder (RGBA).
    fn read_back(raw: &[u8], w: usize, h: usize) -> Vec<u8> {
        let (left, top) = ((CENTER_X - w / 2) / 4, TOP_Y / 4);
        let mut linear = Vec::new();
        for row in 0..h / 4 {
            for col in 0..w / 4 {
                let at = START + block_offset(left + col, top + row, 416, BH);
                let b = &raw[at..at + BLOCK];
                // A block left untouched is transparent in the game (here: zeros).
                if b.iter().all(|v| *v == 0) { linear.extend([0xFC, 0xFD, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0]); } else { linear.extend(b); }
            }
        }
        let mut px = vec![0u32; w * h];
        texture2ddecoder::decode_astc_4_4(&linear, w, h, &mut px).unwrap();
        px.iter().flat_map(|p| { let [b, g, r, a] = p.to_le_bytes(); [r, g, b, a] }).collect()
    }

    #[test]
    fn each_kind_of_seed_gets_its_own_badge() {
        let raw = fake_bntx();
        let blank = hex::encode(Sha256::digest(vec![0u8; 708 / 4 * 72 / 4 * BLOCK]));
        assert!(add_title_badge(&raw, true).is_err(), "unknown area must be refused");
        let mut outs = vec![];
        for ap in [false, true] {
            let (w, h, want) = badge_image(ap).unwrap();
            assert_eq!((w, h), (708, 72), "both badges cover the checked area");
            let (out, report) = add_badge(&raw, ap, &blank).unwrap();
            assert_eq!(report["word"], if ap { "ARCHIPELAGO" } else { "RANDOMIZER" });
            assert_eq!(out.len(), raw.len());
            let changed = (0..raw.len()).step_by(BLOCK).filter(|i| raw[*i..*i + BLOCK] != out[*i..*i + BLOCK]).count();
            assert_eq!(report["blocks"], changed, "nothing else changes");
            let got = read_back(&out, w, h);
            // Mean gap of the picture seen on a dark background.
            let seen = |p: &[u8], k: usize| p[k] as f64 * p[3] as f64 / 255.0;
            let gap: f64 = want.chunks(4).zip(got.chunks(4)).map(|(a, b)| (0..3).map(|k| (seen(a, k) - seen(b, k)).abs()).sum::<f64>() / 3.0).sum::<f64>() / (w * h) as f64;
            assert!(gap < 4.0, "badge badly encoded: {gap:.2}");
            if let Ok(dir) = std::env::var("BADGE_PREVIEW") {
                image::RgbaImage::from_raw(w as u32, h as u32, got).unwrap().save(std::path::Path::new(&dir).join(format!("badge-{ap}.png"))).unwrap();
            }
            println!("{ap}: gap {gap:.2}");
            outs.push(out);
        }
        assert!(outs[0] != outs[1]);
    }

    #[test]
    fn an_installed_seed_gets_the_menu_logo_once() {
        let dir = tempdir::TempDir::new("logo").unwrap();
        let seed = dir.path();
        let mut raw = fake_bntx();
        // Outside the badge: transparent, as the game's own blocks are.
        for block in raw[START..].chunks_mut(BLOCK) { block.copy_from_slice(&[0xFC, 0xFD, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0]); }
        let area = hex::encode(Sha256::digest([0xFCu8, 0xFD, 255, 255, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0].repeat(708 / 4 * 72 / 4)));
        let (title, _) = add_badge(&raw, true, &area).unwrap();
        let path = seed.join("romfs").join(TITLE_BNTX);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, zstd::bulk::compress(&title, 1).unwrap()).unwrap();
        std::fs::write(seed.join("mod.toml"), crate::longshot4::mod_toml("local/oot_randomizer_x", "Seed")).unwrap();
        assert!(!menu_logo(seed).unwrap(), "someone else's mod is left alone");
        std::fs::write(seed.join("manifest.json"), json!({"skips": {"title_badge": {TITLE_BNTX: {}}}}).to_string()).unwrap();
        assert!(menu_logo(seed).unwrap() && !menu_logo(seed).unwrap());
        assert_eq!(std::fs::read_to_string(seed.join("mod.toml")).unwrap().matches("gfx.textures").count(), 1);
        let got = image::open(seed.join(MENU_LOGO)).unwrap().to_rgba8();
        assert_eq!(got.dimensions(), (1664, 1280));
        let (w, h, want) = badge_image(true).unwrap();
        // Mean gap as seen on a dark background, as above.
        let seen = |p: &[u8], k: usize| p[k] as f64 * p[3] as f64 / 255.0;
        let at = |i: usize| got.get_pixel(((CENTER_X - w / 2) / 4 * 4 + i % w) as u32, (TOP_Y + i / w) as u32).0;
        let gap = (0..w * h).map(|i| (0..3).map(|k| (seen(&want[i * 4..i * 4 + 4], k) - seen(&at(i), k)).abs()).sum::<f64>() / 3.0).sum::<f64>() / (w * h) as f64;
        assert!(gap < 4.0 && got.get_pixel(0, 0)[3] == 0, "{gap}");
        // A picture that cannot be made is said, and the seed stays as it was.
        std::fs::remove_file(seed.join(MENU_LOGO)).unwrap();
        std::fs::write(&path, b"x").unwrap();
        assert!(menu_logo(seed).is_err() && !seed.join(MENU_LOGO).exists());
    }

    /// LOGO_SEED=<a copy of a real seed>: its picture, to look at.
    #[test]
    fn logo_of_a_real_seed() {
        if let Ok(dir) = std::env::var("LOGO_SEED") { println!("made: {}", menu_logo(std::path::Path::new(&dir)).unwrap()); }
    }
}
