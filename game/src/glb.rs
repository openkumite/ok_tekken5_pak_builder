//! Keep the original files in the pak. The SDK glTF loader requires node
//! targets. In its working copy, remove the converter's trailing material
//! pointer clips and take their scrolling speeds from the material extras.
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::Value;
use std::ops::Range;

#[derive(Deserialize)]
pub struct Info {
    pub materials: Vec<Value>,
    pub nodes: Vec<Value>,
    #[serde(default)]
    pub skins: Vec<Value>,
}

pub fn prepare(bytes: &mut [u8]) -> Result<Info> {
    let len = bytes.get(12..16).context("short GLB")?;
    let n = u32::from_le_bytes(len.try_into()?) as usize;
    let json = bytes.get_mut(20..20 + n).context("short GLB JSON")?;
    let info: Info = serde_json::from_slice(json)?;
    if info
        .materials
        .iter()
        .any(|m| m["extras"]["scroll"].is_array() && m["name"].as_str().is_none_or(|n| !n.starts_with("t4_")))
    {
        // Keep the original byte offsets, including the start of the BIN chunk.
        let range = pointer_range(json)?;
        json[range].fill(b' ');
    }
    // Film frames use a zero scale for visibility. The SDK pre-transforms
    // static vertices, so a hidden frame would collapse to a single point.
    // Load its full mesh and let the STEP track select it at draw time.
    if info.nodes.iter().any(|n| n["extras"]["film"] == true) {
        for range in film_scales(json, &info)? {
            json[range.clone()].fill(b' ');
            json[range.start..range.start + 7].copy_from_slice(b"[1,1,1]");
        }
    }
    Ok(info)
}

fn film_scales(json: &[u8], info: &Info) -> Result<Vec<Range<usize>>> {
    #[derive(Deserialize)]
    struct Nodes<'a> {
        #[serde(borrow)]
        nodes: Vec<Node<'a>>,
    }
    #[derive(Deserialize)]
    struct Node<'a> {
        #[serde(borrow)]
        scale: Option<&'a serde_json::value::RawValue>,
    }
    let nodes: Nodes = serde_json::from_slice(json)?;
    let mut ranges = vec![];
    for (n, meta) in nodes.nodes.iter().zip(&info.nodes) {
        if meta["extras"]["film"] == true
            && let Some(raw) = n.scale
        {
            let text = raw.get();
            ensure!(text.len() >= 7, "invalid film scale");
            let start = text.as_ptr() as usize - json.as_ptr() as usize;
            ranges.push(start..start + text.len());
        }
    }
    Ok(ranges)
}

fn pointer_range(json: &[u8]) -> Result<Range<usize>> {
    #[derive(Deserialize)]
    struct Clips<'a> {
        #[serde(borrow)]
        animations: Vec<&'a serde_json::value::RawValue>,
    }
    #[derive(Deserialize)]
    struct Name<'a> {
        name: &'a str,
    }
    let clips: Clips = serde_json::from_slice(json)?;
    let mut first = None;
    let mut end = 0;
    for clip in clips.animations {
        let text = clip.get();
        let start = text.as_ptr() as usize - json.as_ptr() as usize;
        if serde_json::from_str::<Name>(text)?.name.starts_with("scroll_") {
            first.get_or_insert(start);
            end = start + text.len();
        } else {
            ensure!(first.is_none(), "unexpected clip after a texture pointer");
        }
    }
    let start = first.context("missing scrolling texture clip")?;
    // Remove the separating comma unless this was the only kind of clip.
    let comma = json[..start].iter().rposition(|b| !b.is_ascii_whitespace()).filter(|&k| json[k] == b',');
    Ok(comma.unwrap_or(start)..end)
}
