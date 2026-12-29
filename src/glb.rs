//! Read and write the binary glTF files of the arenas.
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub struct Source<'a> {
    pub doc: Value,
    bin: &'a [u8],
}

impl<'a> Source<'a> {
    pub fn open(bytes: &'a [u8]) -> Result<Self> {
        let len = u32::from_le_bytes(*bytes.get(12..).and_then(|b| b.first_chunk()).context("short GLB")?) as usize;
        let doc = serde_json::from_slice(bytes.get(20..20 + len).context("short GLB index")?)?;
        Ok(Self { doc, bin: bytes.get(28 + len..).unwrap_or_default() })
    }
    pub fn list(&self, key: &str) -> &[Value] {
        self.doc[key].as_array().map_or(&[], Vec::as_slice)
    }
    fn view(&self, k: &Value) -> Result<(&'a [u8], usize)> {
        let v = &self.doc["bufferViews"][k.as_u64().context("no buffer view")? as usize];
        let start = v["byteOffset"].as_u64().unwrap_or_default() as usize;
        let len = v["byteLength"].as_u64().context("no view length")? as usize;
        let data = self.bin.get(start..start.saturating_add(len)).context("view outside the file")?;
        Ok((data, v["byteStride"].as_u64().unwrap_or_default() as usize))
    }
    // Every component of an accessor, by its bytes.
    fn each<T>(&self, k: &Value, read: impl Fn(u64, &[u8]) -> Option<T>) -> Result<Vec<T>> {
        let a = &self.doc["accessors"][k.as_u64().context("no accessor")? as usize];
        let kind = a["componentType"].as_u64().context("no component type")?;
        let size = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            _ => 4,
        };
        let width = match a["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            Some("MAT4") => 16,
            _ => anyhow::bail!("unknown accessor type"),
        };
        let (data, stride) = self.view(&a["bufferView"])?;
        let start = a["byteOffset"].as_u64().unwrap_or_default() as usize;
        let stride = if stride == 0 { size * width } else { stride };
        let count = a["count"].as_u64().context("no count")? as usize;
        ensure!(count <= data.len(), "accessor outside its view");
        let mut out = Vec::with_capacity(count * width);
        for i in 0..count {
            for c in 0..width {
                let at = start + i * stride + c * size;
                let bytes = data.get(at..at + size).context("accessor outside its view")?;
                out.push(read(kind, bytes).context("unknown component type")?);
            }
        }
        Ok(out)
    }
    pub fn floats(&self, k: &Value) -> Result<Vec<f32>> {
        self.each(k, |kind, b| match kind {
            5126 => Some(f32::from_le_bytes(b.try_into().ok()?)),
            5121 => Some(f32::from(b[0]) / 255.),
            5122 => Some(f32::from(i16::from_le_bytes(b.try_into().ok()?)) / 32767.),
            5123 => Some(f32::from(u16::from_le_bytes(b.try_into().ok()?)) / 65535.),
            _ => None,
        })
    }
    pub fn indices(&self, k: &Value) -> Result<Vec<u32>> {
        self.each(k, |kind, b| match kind {
            5125 => Some(u32::from_le_bytes(b.try_into().ok()?)),
            5123 => Some(u32::from(u16::from_le_bytes(b.try_into().ok()?))),
            5121 => Some(u32::from(b[0])),
            _ => None,
        })
    }
    pub fn png(&self, image: usize) -> Result<&'a [u8]> {
        Ok(self.view(&self.doc["images"][image]["bufferView"])?.0)
    }
    /// The size of a picture, from its header.
    pub fn size(&self, image: usize) -> Result<[u32; 2]> {
        let png = self.png(image)?;
        let at = |o: usize| Some(u32::from_be_bytes(*png.get(o..)?.first_chunk()?));
        let size = [at(16), at(20)].map(|v| v.unwrap_or_default());
        ensure!(size[0] > 0 && size[1] > 0, "bad picture");
        Ok(size)
    }
}

#[derive(Default)]
pub struct Writer {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    images: Vec<Value>,
    pictures: BTreeMap<Vec<u8>, usize>,
    pub materials: Vec<Value>,
    meshes: Vec<Value>,
    nodes: Vec<Value>,
    roots: Vec<usize>,
    pub skins: Vec<Value>,
    pub animations: Vec<Value>,
    // The key times of clips, by their frames and the step between keys.
    times: BTreeMap<(usize, usize), usize>,
}

// The frames that keep a key: every STEP, and the last. Zero keeps one.
fn keys(count: usize, step: usize) -> impl Iterator<Item = usize> {
    let last = if step == 0 { 0 } else { count - 1 };
    (0..last).step_by(step.max(1)).chain([last])
}

// The widest step from which straight lines give every frame back.
fn widest<const N: usize>(d: &[[f32; N]], close: f32) -> usize {
    if d.iter().all(|v| v.iter().zip(&d[0]).all(|(a, b)| (a - b).abs() <= close / 2.)) {
        return 0;
    }
    let fits = |&step: &usize| {
        let ends: Vec<usize> = keys(d.len(), step).collect();
        ends.windows(2).all(|w| {
            (w[0]..w[1]).all(|f| {
                let t = (f - w[0]) as f32 / (w[1] - w[0]) as f32;
                (0..N).all(|c| (d[w[0]][c] * (1. - t) + d[w[1]][c] * t - d[f][c]).abs() <= close)
            })
        })
    };
    [16, 8, 4, 2].into_iter().find(fits).unwrap_or(1)
}

impl Writer {
    fn view(&mut self, data: &[u8]) -> usize {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        self.views.push(json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": data.len()}));
        self.bin.extend_from_slice(data);
        self.views.len() - 1
    }
    fn accessor(&mut self, data: &[u8], kind: u32, count: usize, shape: &str) -> usize {
        let view = self.view(data);
        self.accessors.push(json!({"bufferView": view, "componentType": kind, "count": count, "type": shape}));
        self.accessors.len() - 1
    }
    pub fn floats(&mut self, v: &[f32], width: usize) -> Result<usize> {
        let shape = match width {
            1 => "SCALAR",
            2 => "VEC2",
            3 => "VEC3",
            4 => "VEC4",
            16 => "MAT4",
            _ => anyhow::bail!("bad accessor width"),
        };
        ensure!(!v.is_empty() && v.len().is_multiple_of(width), "bad accessor length");
        ensure!(v.iter().all(|v| v.is_finite()), "bad number in an arena");
        let bytes: Vec<u8> = v.iter().flat_map(|v| v.to_le_bytes()).collect();
        let k = self.accessor(&bytes, 5126, v.len() / width, shape);
        if width == 1 || width == 3 {
            let bound = |pick: fn(f32, f32) -> f32, start: f32| -> Vec<f32> {
                (0..width).map(|c| v.iter().skip(c).step_by(width).copied().fold(start, pick)).collect()
            };
            self.accessors[k]["min"] = json!(bound(f32::min, f32::INFINITY));
            self.accessors[k]["max"] = json!(bound(f32::max, f32::NEG_INFINITY));
        }
        Ok(k)
    }
    pub fn indices(&mut self, v: &[u32]) -> usize {
        let bytes: Vec<u8> = v.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.accessor(&bytes, 5125, v.len(), "SCALAR")
    }
    pub fn joints(&mut self, v: &[u32]) -> Result<usize> {
        let bytes: Vec<u8> = v.iter().map(|&v| u8::try_from(v)).collect::<Result<_, _>>()?;
        Ok(self.accessor(&bytes, 5121, v.len() / 4, "VEC4"))
    }
    /// A new entry for a picture. Its bytes are stored only once.
    pub fn image(&mut self, from: &Source, image: usize) -> Result<usize> {
        let png = from.png(image)?;
        let view = match self.pictures.get(png) {
            Some(&view) => view,
            None => {
                let view = self.view(png);
                self.pictures.insert(png.to_vec(), view);
                view
            }
        };
        self.images.push(json!({"bufferView": view, "mimeType": "image/png"}));
        Ok(self.images.len() - 1)
    }
    pub fn mesh(&mut self, primitive: Value) -> usize {
        self.meshes.push(json!({"primitives": [primitive]}));
        self.meshes.len() - 1
    }
    pub fn node(&mut self, node: Value) -> usize {
        self.nodes.push(node);
        self.roots.push(self.nodes.len() - 1);
        self.nodes.len() - 1
    }
    pub fn child(&mut self, parent: usize, node: Value) -> usize {
        self.nodes.push(node);
        let k = self.nodes.len() - 1;
        match self.nodes[parent]["children"].as_array_mut() {
            Some(list) => list.push(k.into()),
            None => self.nodes[parent]["children"] = json!([k]),
        }
        k
    }
    /// A clip at 60 frames a second: the places of its first joint and the
    /// turns of all it moves. Keys that a straight line gives back are left out.
    pub fn clip(
        &mut self,
        name: &str,
        root: usize,
        places: &[[f32; 3]],
        turns: &[(usize, Vec<[f32; 4]>)],
    ) -> Result<()> {
        let count = places.len();
        ensure!(count > 0 && turns.iter().all(|t| t.1.len() == count), "uneven clip {name}");
        let (mut samplers, mut channels) = (vec![], vec![]);
        let mut track = |this: &mut Self, node: usize, path: &str, step: usize, output: usize| -> Result<()> {
            let input = match this.times.get(&(count, step)) {
                Some(&k) => k,
                None => {
                    let k = this.floats(&keys(count, step).map(|f| f as f32 / 60.).collect::<Vec<_>>(), 1)?;
                    this.times.insert((count, step), k);
                    k
                }
            };
            samplers.push(json!({"input": input, "output": output}));
            channels.push(json!({"sampler": samplers.len() - 1, "target": {"node": node, "path": path}}));
            Ok(())
        };
        let step = widest(places, 0.5);
        let output = self.floats(&keys(count, step).flat_map(|f| places[f]).collect::<Vec<_>>(), 3)?;
        track(self, root, "translation", step, output)?;
        for (node, turns) in turns {
            let mut last = [0.; 4];
            let turns: Vec<[f32; 4]> = turns
                .iter()
                .map(|q| {
                    let far = q.iter().zip(last).map(|(a, b)| a * b).sum::<f32>() < 0.;
                    last = if far { q.map(|v| -v) } else { *q };
                    last
                })
                .collect();
            let step = widest(&turns, 0.001);
            let bytes: Vec<u8> = keys(count, step)
                .flat_map(|f| turns[f])
                .flat_map(|v| ((v * 32767.).round() as i16).to_le_bytes())
                .collect();
            let output = self.accessor(&bytes, 5122, bytes.len() / 8, "VEC4");
            self.accessors[output]["normalized"] = json!(true);
            track(self, *node, "rotation", step, output)?;
        }
        self.animations.push(json!({"name": name, "samplers": samplers, "channels": channels}));
        Ok(())
    }
    pub fn finish(mut self) -> Result<Vec<u8>> {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let textures: Vec<Value> = (0..self.images.len()).map(|k| json!({"source": k})).collect();
        let mut doc = json!({
            "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": self.roots}],
            "buffers": [{"byteLength": self.bin.len()}], "bufferViews": self.views, "accessors": self.accessors,
            "images": self.images, "textures": textures, "materials": self.materials,
            "meshes": self.meshes, "nodes": self.nodes,
        });
        // glTF does not allow empty lists.
        for (key, list) in [("skins", self.skins), ("animations", self.animations)] {
            if !list.is_empty() {
                doc[key] = list.into();
            }
        }
        let mut json = serde_json::to_vec(&doc)?;
        json.resize(json.len().next_multiple_of(4), b' ');
        let mut out = b"glTF\x02\0\0\0".to_vec();
        out.extend(u32::try_from(28 + json.len() + self.bin.len())?.to_le_bytes());
        for (kind, data) in [(b"JSON", &json), (b"BIN\0", &self.bin)] {
            out.extend(u32::try_from(data.len())?.to_le_bytes());
            out.extend(kind);
            out.extend(data);
        }
        Ok(out)
    }
}
