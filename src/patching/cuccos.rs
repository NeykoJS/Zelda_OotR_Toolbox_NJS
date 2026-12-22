//! Cuccos to bring back (chicken_count): the cucco lady's pen in Kakariko (patching/cuccos.py).
use super::flowedit::*;
use crate::evfl::parse_flow;
use crate::formats::{byml, msbt};
use anyhow::{anyhow, bail, Result};

pub const FLOW: &str = "Minigame_CatchCucco";
pub const LOGIC_MODULE: &str = "Logic/MiniGame_CatchCucco_c69b.logic.module.ainb";
const MESSAGE_FILE: &str = "EventFlowMsg/Npc_Hylia_049_Child.msbt";
const REMAINING: &str = "Npc_Hylia_049_Child_HowManyCuccos";
const LINES: [&str; 4] = ["Talk_19", "Talk_21", "Talk_21_1", "Talk_40"];
const SPAN_ON: &[u8] = b"\x0e\x00\x00\x03\x00\x02\x00\x00\x00";
const SPAN_OFF: &[u8] = b"\x0e\x00\x00\x03\x00\x02\x00\xff\xff";
const VANILLA: i64 = 7;
const COMPARE: usize = 17;
const SET: usize = 18;
const NODE_TABLE: usize = 0x74;
const NODE_SIZE: usize = 0x3c;

fn check_count(count: i64) -> Result<i64> {
    if !(1..=VANILLA).contains(&count) { bail!("Cucco count out of range."); }
    Ok(count)
}

pub fn patch_flow(raw: &[u8], count: i64) -> Result<Vec<u8>> {
    if check_count(count)? == VANILLA { return Ok(raw.to_vec()); }
    let mut flow = parse_flow(raw)?;
    let fc = flow.chart_mut();
    for name in ["Event3", "Event82"] {
        let e = event(fc, name);
        let ok = e.and_then(|e| fc.events[e].params()).map(|p| p.get("GameDataName") == Some(&s(REMAINING)) && p.get("Value") == Some(&i(VANILLA as i32))).unwrap_or(false);
        if !ok { bail!("Unexpected cucco count event: {name}"); }
        set_param(fc, e.unwrap(), "Value", i(count as i32))?;
    }
    write(&flow)
}

fn u32at(b: &[u8], at: usize) -> u32 { u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) }
fn i16at(b: &[u8], at: usize) -> i16 { i16::from_le_bytes(b[at..at + 2].try_into().unwrap()) }
fn i32at(b: &[u8], at: usize) -> i32 { i32::from_le_bytes(b[at..at + 4].try_into().unwrap()) }

/// The pen's logic module for `count` cuccos (in place, same size).
pub fn patch_logic(raw: &[u8], count: i64) -> Result<Vec<u8>> {
    if check_count(count)? == VANILLA { return Ok(raw.to_vec()); }
    let doc = crate::ainb::load_dict(raw)?;
    let nodes = doc["Nodes"].as_array().ok_or_else(|| anyhow!("Unexpected cucco pen logic module."))?;
    if nodes.len() != 79 || nodes[COMPARE]["Name"] != "OperateCompareInt" || nodes[9]["Name"] != "OperateBoolCount" { bail!("Unexpected cucco pen logic module."); }
    let io_offset = u32at(raw, 13 * 4) as usize;
    let multi_offset = u32at(raw, 14 * 4) as usize;
    let int_inputs = u32at(raw, io_offset) as usize;
    let bool_inputs = u32at(raw, io_offset + 8) as usize;
    let bool_outputs = u32at(raw, io_offset + 12) as usize;
    let mut result = raw.to_vec();
    let io_base = |index: usize, kind: usize| -> Result<(usize, usize)> {
        let node = NODE_TABLE + index * NODE_SIZE;
        if i16at(raw, node + 2) as usize != index { bail!("Cucco pen node table misread."); }
        let params = u32at(raw, node + 0x14) as usize;
        let at = params + 0x30 + 16 * kind;
        Ok((u32at(raw, at) as usize, u32at(raw, at + 8) as usize))
    };
    let at = int_inputs + io_base(COMPARE, 0)?.0 * 0x10;
    if (i16at(raw, at + 4), i32at(raw, at + 0xc)) != (-1, VANILLA as i32) { bail!("Cucco pen count misread."); }
    result[at + 0xc..at + 0x10].copy_from_slice(&((count - 1) as i32).to_le_bytes());
    let window = -100 - i16at(raw, bool_inputs + io_base(SET, 1)?.0 * 0x10 + 4) as i64;
    let entry = multi_offset + ((window + 1) * 8) as usize;
    if (i16at(raw, entry), i16at(raw, entry + 2)) != (COMPARE as i16, 2) { bail!("Cucco pen flag source misread."); }
    result[entry + 2..entry + 4].copy_from_slice(&1i16.to_le_bytes());
    let first = io_base(COMPARE, 1)?.1;
    for (position, used) in [(1, true), (2, false)] {
        let at = bool_outputs + (first + position) * 4;
        let flags = u32at(raw, at);
        let v = if used { flags | 1 << 31 } else { flags & !(1 << 31) };
        result[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    // Same check as the Python: only the count, the flag source and the output flags changed.
    let after = crate::ainb::load_dict(&result)?;
    let n = &after["Nodes"];
    if n[COMPARE]["Parameters"]["Inputs"]["Int"][0]["Default Value"] != count - 1 || n[SET]["Parameters"]["Inputs"]["Bool"][0]["Sources"][1]["Output Index"] != 1 {
        bail!("The cucco pen patch changed more than its count.");
    }
    Ok(result)
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from > hay.len() { return None; }
    hay[from..].windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

fn spans(text: &[u8]) -> Result<Vec<(usize, usize)>> {
    let mut out = vec![];
    let mut at = 0;
    while let Some(start) = find(text, SPAN_ON, at) {
        let start = start + SPAN_ON.len();
        let end = find(text, SPAN_OFF, start).ok_or_else(|| anyhow!("Unclosed colour span in the cucco lines."))?;
        out.push((start, end));
        at = end + SPAN_OFF.len();
    }
    Ok(out)
}

fn number(span: &[u8]) -> usize {
    let mut words = vec!["7", "seven", "sieben", "sept", "sette", "zeven", "sete", "siedem", "siódemkę", "siódemka", "семь", "семерых"];
    words.sort_by_key(|w| std::cmp::Reverse(w.len()));
    for word in words {
        let token = word.as_bytes();
        if span.starts_with(token) {
            let rest = &span[token.len()..(token.len() + 1).min(span.len())];
            let skip = if word == "7" { !rest.is_empty() && rest[0].is_ascii_digit() } else { !(rest.is_empty() || rest == b" ") };
            if skip { continue; }
            return token.len();
        }
    }
    0
}

fn patch_message_file(raw: &[u8], count: i64) -> Result<Vec<u8>> {
    let mut message = msbt::load(raw)?;
    let mut replaced = 0;
    for label in LINES {
        let index = message.index(label).ok_or_else(|| anyhow!("Cucco line not found: {label}"))? as usize;
        let mut text = message.texts[index].clone();
        for (start, end) in spans(&text)?.into_iter().rev() {
            let length = number(&text[start..end]);
            if length > 0 {
                let mut t = text[..start].to_vec();
                t.extend_from_slice(count.to_string().as_bytes());
                t.extend_from_slice(&text[start + length..]);
                text = t;
                replaced += 1;
            }
        }
        message.texts[index] = text;
    }
    if replaced == 0 { bail!("No cucco count found in her lines."); }
    Ok(msbt::dump(&message))
}

pub fn patch_messages(archive: &[u8], count: i64) -> Result<Vec<u8>> {
    if check_count(count)? == VANILLA { return Ok(archive.to_vec()); }
    let mut files = byml::sarc(archive)?;
    let pos = files.iter().position(|(p, _)| p == MESSAGE_FILE).ok_or_else(|| anyhow!("Cucco lines not found in the message archive."))?;
    files[pos].1 = patch_message_file(&files[pos].1, count)?;
    Ok(byml::build_sarc(&files, 8))
}
