//! A small software renderer for egui's triangle meshes. Anti-aliasing is already
//! part of the geometry, so it only has to fill, texture and blend.
use egui::epaint::{ImageDelta, Primitive, Vertex};
use egui::{ClippedPrimitive, Color32, ImageData, TextureId};
use std::collections::HashMap;

struct Texture {
    width: usize,
    height: usize,
    pixels: Vec<Color32>,
}

#[derive(Default)]
pub struct Painter {
    textures: HashMap<TextureId, Texture>,
}

/// Vertex positions are snapped to 1/256 of a pixel so that the edge tests are
/// exact: neighbouring triangles never overlap or leave gaps.
const SUB: i64 = 256;

impl Painter {
    pub fn set_texture(&mut self, id: TextureId, delta: &ImageDelta) {
        let pixels: Vec<Color32> = match &delta.image {
            ImageData::Color(image) => image.pixels.clone(),
            ImageData::Font(image) => image.srgba_pixels(None).collect(),
        };
        let [w, h] = delta.image.size();
        match delta.pos {
            None => {
                self.textures.insert(id, Texture { width: w, height: h, pixels });
            }
            Some([x, y]) => {
                if let Some(t) = self.textures.get_mut(&id) {
                    for row in 0..h {
                        let at = (y + row) * t.width + x;
                        t.pixels[at..at + w].copy_from_slice(&pixels[row * w..(row + 1) * w]);
                    }
                }
            }
        }
    }

    pub fn free_texture(&mut self, id: TextureId) {
        self.textures.remove(&id);
    }

    /// `frame` holds `width * height` pixels as 0x00RRGGBB.
    pub fn paint(&self, frame: &mut [u32], width: u32, height: u32, scale: f32, background: Color32, primitives: &[ClippedPrimitive]) {
        frame.fill(pack(background.r() as u32, background.g() as u32, background.b() as u32));
        for p in primitives {
            let Primitive::Mesh(mesh) = &p.primitive else { continue };
            let Some(texture) = self.textures.get(&mesh.texture_id) else { continue };
            let clip = [
                ((p.clip_rect.min.x * scale).round().max(0.0) as i64).min(width as i64),
                ((p.clip_rect.min.y * scale).round().max(0.0) as i64).min(height as i64),
                ((p.clip_rect.max.x * scale).round().max(0.0) as i64).min(width as i64),
                ((p.clip_rect.max.y * scale).round().max(0.0) as i64).min(height as i64),
            ];
            for t in mesh.indices.chunks_exact(3) {
                let v = [&mesh.vertices[t[0] as usize], &mesh.vertices[t[1] as usize], &mesh.vertices[t[2] as usize]];
                triangle(frame, width as usize, clip, scale, texture, v);
            }
        }
    }
}

fn pack(r: u32, g: u32, b: u32) -> u32 {
    (r << 16) | (g << 8) | b
}

/// Premultiplied "source over destination".
fn blend(dst: &mut u32, [r, g, b, a]: [u32; 4]) {
    if a >= 255 {
        *dst = pack(r.min(255), g.min(255), b.min(255));
    } else if r | g | b | a != 0 {
        let keep = 255 - a;
        let mix = |src: u32, shift: u32| (src + (((*dst >> shift) & 255) * keep + 127) / 255).min(255);
        *dst = pack(mix(r, 16), mix(g, 8), mix(b, 0));
    }
}

fn channels(c: Color32) -> [f32; 4] {
    [c.r() as f32, c.g() as f32, c.b() as f32, c.a() as f32]
}

/// Bilinear sample at a position given in texels.
fn sample(t: &Texture, x: f32, y: f32) -> [f32; 4] {
    let (x, y) = ((x - 0.5).max(0.0), (y - 0.5).max(0.0));
    let (x0, y0) = ((x as usize).min(t.width - 1), (y as usize).min(t.height - 1));
    let (x1, y1) = ((x0 + 1).min(t.width - 1), (y0 + 1).min(t.height - 1));
    let (fx, fy) = ((x - x0 as f32).clamp(0.0, 1.0), (y - y0 as f32).clamp(0.0, 1.0));
    let [a, b, c, d] = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| channels(t.pixels[y * t.width + x]));
    std::array::from_fn(|i| {
        let top = a[i] + (b[i] - a[i]) * fx;
        let bottom = c[i] + (d[i] - c[i]) * fx;
        top + (bottom - top) * fy
    })
}

fn triangle(frame: &mut [u32], stride: usize, clip: [i64; 4], scale: f32, texture: &Texture, mut v: [&Vertex; 3]) {
    let snap = |v: &Vertex| ((v.pos.x * scale * SUB as f32).round() as i64, (v.pos.y * scale * SUB as f32).round() as i64);
    let mut p = v.map(snap);
    let cross = |a: (i64, i64), b: (i64, i64), c: (i64, i64)| (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
    let mut area = cross(p[0], p[1], p[2]);
    if area == 0 {
        return;
    }
    if area < 0 {
        p.swap(1, 2);
        v.swap(1, 2);
        area = -area;
    }
    let min_x = (p.iter().map(|p| p.0).min().unwrap_or(0) / SUB).max(clip[0]);
    let min_y = (p.iter().map(|p| p.1).min().unwrap_or(0) / SUB).max(clip[1]);
    let max_x = (p.iter().map(|p| p.0).max().unwrap_or(0) / SUB + 1).min(clip[2]);
    let max_y = (p.iter().map(|p| p.1).max().unwrap_or(0) / SUB + 1).min(clip[3]);
    if min_x >= max_x || min_y >= max_y {
        return;
    }

    // Edge i is opposite vertex i. A pixel centre on a shared edge belongs to
    // exactly one of the two triangles (top-left rule).
    let edges = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])];
    let bias = edges.map(|(a, b)| if b.1 < a.1 || (b.1 == a.1 && b.0 > a.0) { 0 } else { -1 });
    let start = (min_x * SUB + SUB / 2, min_y * SUB + SUB / 2);
    let mut row: [i64; 3] = std::array::from_fn(|i| cross(edges[i].0, edges[i].1, start) + bias[i]);
    let step_x: [i64; 3] = std::array::from_fn(|i| -(edges[i].1 .1 - edges[i].0 .1) * SUB);
    let step_y: [i64; 3] = std::array::from_fn(|i| (edges[i].1 .0 - edges[i].0 .0) * SUB);

    let colors = v.map(|v| channels(v.color));
    let uv = v.map(|v| (v.uv.x * texture.width as f32, v.uv.y * texture.height as f32));
    let flat_uv = uv[0] == uv[1] && uv[1] == uv[2];
    // Most of the window is flat colour: work it out once per triangle.
    let solid = (flat_uv && v[0].color == v[1].color && v[1].color == v[2].color).then(|| {
        let t = sample(texture, uv[0].0, uv[0].1);
        std::array::from_fn::<u32, 4, _>(|i| (colors[0][i] * t[i] / 255.0 + 0.5) as u32)
    });
    let inv = 1.0 / area as f32;

    for y in min_y..max_y {
        let mut e = row;
        let line = &mut frame[y as usize * stride..][..stride];
        for dst in &mut line[min_x as usize..max_x as usize] {
            if e[0] >= 0 && e[1] >= 0 && e[2] >= 0 {
                let color = solid.unwrap_or_else(|| {
                    let w: [f32; 3] = std::array::from_fn(|i| (e[i] - bias[i]) as f32 * inv);
                    let lerp = |a: f32, b: f32, c: f32| a * w[0] + b * w[1] + c * w[2];
                    let t = sample(texture, lerp(uv[0].0, uv[1].0, uv[2].0), lerp(uv[0].1, uv[1].1, uv[2].1));
                    std::array::from_fn(|i| (lerp(colors[0][i], colors[1][i], colors[2][i]) * t[i] / 255.0 + 0.5) as u32)
                });
                blend(dst, color);
            }
            for i in 0..3 {
                e[i] += step_x[i];
            }
        }
        for i in 0..3 {
            row[i] += step_y[i];
        }
    }
}
