//! zstd with the game's dictionaries (inspect_resources.dictionaries / decompress).
use super::byml::sarc;
use super::nup::Nup;
use anyhow::{bail, Result};
use std::io::Read;

pub type Dictionaries = Vec<(String, Vec<u8>)>;

pub fn plain_decompress(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    zstd::stream::read::Decoder::new(data)?.read_to_end(&mut out)?;
    Ok(out)
}

pub fn dictionaries(nup: &Nup) -> Result<Dictionaries> {
    sarc(&plain_decompress(&nup.read_latest("romfs/Pack/ZsDic.pack.zs")?)?)
}

pub fn dict_id(raw: &[u8]) -> u32 { zstd::zstd_safe::get_dict_id_from_dict(raw).map(|v| v.get()).unwrap_or(0) }

pub fn frame_dict_id(data: &[u8]) -> u32 { zstd::zstd_safe::get_dict_id_from_frame(data).map(|v| v.get()).unwrap_or(0) }

pub fn decompress(data: &[u8], dicts: &Dictionaries) -> Result<Vec<u8>> {
    let ident = frame_dict_id(data);
    if ident != 0 {
        for (_, raw) in dicts {
            if dict_id(raw) == ident {
                let mut out = Vec::new();
                zstd::stream::read::Decoder::with_dictionary(std::io::BufReader::new(data), raw)?.read_to_end(&mut out)?;
                return Ok(out);
            }
        }
        bail!("Missing dictionary {ident}");
    }
    plain_decompress(data)
}

/// Dictionary of a compressed member (by its frame's dictionary id), if any.
pub fn dictionary_of<'a>(data: &[u8], dicts: &'a Dictionaries) -> Option<&'a [u8]> {
    let ident = frame_dict_id(data);
    if ident == 0 { return None; }
    dicts.iter().find(|(_, raw)| dict_id(raw) == ident).map(|(_, r)| r.as_slice())
}

/// Compress `raw` with the dictionary of the resource it replaces (level 10), and check
/// the round trip (randomizer_core.recompress).
pub fn recompress(raw: &[u8], original: &[u8], dicts: &Dictionaries) -> Result<Vec<u8>> {
    let ident = frame_dict_id(original);
    let encoded = if ident != 0 {
        let matched: Vec<&Vec<u8>> = dicts.iter().filter(|(_, d)| dict_id(d) == ident).map(|(_, d)| d).collect();
        if matched.len() != 1 { bail!("Compression dictionary ambiguous or missing."); }
        zstd::bulk::Compressor::with_dictionary(10, matched[0])?.compress(raw)?
    } else {
        zstd::bulk::Compressor::new(10)?.compress(raw)?
    };
    if decompress(&encoded, dicts)? != raw { bail!("Recompression check failed."); }
    Ok(encoded)
}