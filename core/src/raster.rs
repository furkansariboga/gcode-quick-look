//! Draws a still picture without a GPU: for thumbnails, and for tests.

use crate::camera::Camera;
use crate::model::Model;

/// Pixels per output pixel, in each direction.
const SCALE: usize = 2;
const MAX_SIZE: u32 = 2048;
/// Pixels to look at for one picture: a few seconds. Real files stay far below.
const MAX_WORK: f64 = 5e8;

struct Canvas {
    width: usize,
    height: usize,
    color: Vec<[u8; 4]>,
    depth: Vec<f32>,
}

/// x and y in pixels, and the depth toward the viewer.
type Point = [f64; 3];

impl Canvas {
    fn triangle(&mut self, p: [Point; 3], light: [f32; 3], base: [u8; 3]) {
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
        if area == 0.0 || !area.is_finite() {
            return;
        }
        // Float to integer casts saturate, so this can't leave the canvas.
        let range = |k: usize, size: usize| {
            let lo = p.iter().map(|q| q[k]).fold(f64::INFINITY, f64::min).floor() as usize;
            let hi = p.iter().map(|q| q[k]).fold(f64::NEG_INFINITY, f64::max).ceil() as usize;
            lo..hi.min(size)
        };
        let columns = range(0, self.width);
        for y in range(1, self.height) {
            let py = y as f64 + 0.5;
            // The part of the row that is inside of all three sides. One pixel
            // more on both ends leaves the exact decision to the test below.
            let (mut lo, mut hi) = (columns.start as f64, columns.end as f64);
            for (a, b) in [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])] {
                let slope = (a[1] - b[1]) / area;
                let start = (a[0] * (b[1] - py) - b[0] * (a[1] - py)) / area; // at x = 0
                let zero = -start / slope;
                if slope > 0.0 {
                    lo = lo.max(zero - 1.5);
                } else if slope < 0.0 {
                    hi = hi.min(zero + 1.5);
                }
            }
            for x in lo as usize..(hi.ceil() as usize).min(columns.end) {
                let px = x as f64 + 0.5;
                let w0 = ((p[1][0] - px) * (p[2][1] - py) - (p[2][0] - px) * (p[1][1] - py)) / area;
                let w1 = ((p[2][0] - px) * (p[0][1] - py) - (p[0][0] - px) * (p[2][1] - py)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = (w0 * p[0][2] + w1 * p[1][2] + w2 * p[2][2]) as f32;
                let i = y * self.width + x;
                if z > self.depth[i] {
                    self.depth[i] = z;
                    let l = w0 as f32 * light[0] + w1 as f32 * light[1] + w2 as f32 * light[2];
                    let [r, g, b] = base.map(|c| (f32::from(c) * l) as u8);
                    self.color[i] = [r, g, b, 255];
                }
            }
        }
    }

    /// Ignores the part outside of the canvas.
    fn line(&mut self, a: Point, b: Point, [red, green, blue]: [u8; 3]) {
        let steps = (b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil().clamp(1.0, 10_000.0);
        for s in 0..=steps as usize {
            let t = s as f64 / steps;
            let [x, y, z] = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t);
            for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let (x, y) = (x + dx, y + dy);
                if x < 0.0 || y < 0.0 || x >= self.width as f64 || y >= self.height as f64 {
                    continue;
                }
                let i = y as usize * self.width + x as usize;
                if z as f32 >= self.depth[i] {
                    self.color[i] = [red, green, blue, 255];
                }
            }
        }
    }
}

/// Premultiplied RGBA, top row first. The size is limited to 2048 x 2048.
pub fn render(model: &Model, width: u32, height: u32) -> Vec<u8> {
    let (out_width, out_height) = (width.clamp(1, MAX_SIZE) as usize, height.clamp(1, MAX_SIZE) as usize);
    let (w, h) = (out_width * SCALE, out_height * SCALE);
    let mut canvas = Canvas { width: w, height: h, color: vec![[0; 4]; w * h], depth: vec![f32::NEG_INFINITY; w * h] };

    let mut camera = Camera::default();
    camera.set_model(model.view_size, model.reach);
    camera.set_viewport(w as f64, h as f64);
    let axes = [camera.right(), camera.up(), camera.back()];
    let turn = |v: [f32; 3]| axes.map(|a| (0..3).map(|k| a[k] * f64::from(v[k])).sum::<f64>());
    let scale = camera.points_per_unit();
    let place = |p: [f32; 3]| {
        let [x, y, z] = turn(p);
        [w as f64 / 2.0 + x * scale, h as f64 / 2.0 - y * scale, z]
    };
    let light = |n: [f32; 3]| {
        let mut n = turn(n);
        if n[2] < 0.0 {
            n = n.map(|c| -c); // both sides are lit
        }
        (0.45 + 0.6 * (-0.35 * n[0] + 0.5 * n[1] + 0.79 * n[2]).clamp(0.0, 1.0)).min(1.0) as f32
    };
    // When all moves together are too much work, only some of them are drawn.
    let side = if model.tube > 0.0 { 18 } else { 12 }; // indices of one move
    let canvas_size = (w * h) as f64;
    let work = |t: &[u32]| {
        let [a, b, c] = [0, 1, 2].map(|k| place(model.positions[t[k] as usize]));
        let area = ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0;
        let rows = a[1].max(b[1]).max(c[1]) - a[1].min(b[1]).min(c[1]);
        area.min(canvas_size) + 16.0 * rows.min(h as f64)
    };
    let solids = || model.groups.iter().filter(|g| !g.kind.is_travel());
    let total: f64 = solids().flat_map(|g| g.indices.chunks_exact(3)).map(work).sum();
    let every = (total / MAX_WORK).ceil().max(1.0) as usize;
    let mut solid = false;
    for g in solids() {
        for t in g.indices.chunks(side).step_by(every).flat_map(|m| m.chunks_exact(3)) {
            let i = [t[0] as usize, t[1] as usize, t[2] as usize];
            canvas.triangle(i.map(|i| place(model.positions[i])), i.map(|i| light(model.normals[i])), g.color);
            solid = true;
        }
    }
    // A picture of nothing but rapid moves is better than none.
    for g in model.groups.iter().filter(|g| !solid && g.kind.is_travel()) {
        for e in g.indices.chunks_exact(2) {
            canvas.line(place(model.lines[e[0] as usize]), place(model.lines[e[1] as usize]), g.color);
        }
    }

    let mut pixels = Vec::with_capacity(out_width * out_height * 4);
    for y in 0..out_height {
        for x in 0..out_width {
            let mut sum = [0u32; 4];
            for j in 0..SCALE * SCALE {
                let p = canvas.color[(y * SCALE + j / SCALE) * w + x * SCALE + j % SCALE];
                for k in 0..4 {
                    sum[k] += u32::from(p[k]);
                }
            }
            pixels.extend(sum.map(|s| (s / (SCALE * SCALE) as u32) as u8));
        }
    }
    pixels
}
