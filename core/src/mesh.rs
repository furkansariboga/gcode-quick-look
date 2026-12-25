//! Turns moves into triangles and lines, in the order of the file.

use crate::model::{Group, Kind, LoadOptions, Model, Result};
use crate::path::{Path, Point, Run};

pub const KINDS: [Kind; 20] = [
    Kind::OuterWall,
    Kind::InnerWall,
    Kind::Overhang,
    Kind::TopSurface,
    Kind::BottomSurface,
    Kind::SolidInfill,
    Kind::Infill,
    Kind::Bridge,
    Kind::GapFill,
    Kind::Ironing,
    Kind::Support,
    Kind::Interface,
    Kind::Skirt,
    Kind::Tower,
    Kind::Other,
    Kind::Extrusion,
    Kind::Travel,
    Kind::Cut,
    Kind::Drill,
    Kind::Rapid,
];
/// Colors by height, for kinds that have no color of their own.
const BANDS: usize = 24;
const MAX_STEPS: usize = 5000;
/// The slider steps of a program without layers.
const PARTS: usize = 400;
const DEFAULT_WIDTH: f32 = 0.42;
/// How many times the moves may cover the picture. More keeps a GPU busy for
/// seconds. Large prints need less than a tenth of it.
const MAX_COVER: f64 = 1000.0;

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Point, b: Point) -> Point {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: Point) -> Option<Point> {
    let length = dot(a, a).sqrt();
    (length > 1e-9).then(|| a.map(|c| c / length))
}

fn mix(stops: &[[u8; 3]], t: f64) -> [u8; 3] {
    let at = t.clamp(0.0, 1.0) * (stops.len() - 1) as f64;
    let i = (at as usize).min(stops.len() - 2);
    let f = at - i as f64;
    [0, 1, 2].map(|k| (f64::from(stops[i][k]) * (1.0 - f) + f64::from(stops[i + 1][k]) * f) as u8)
}

/// Rows of three points along a run.
struct Sweep<'a> {
    model: &'a mut Model,
    /// Half the width and the height of a printed line; or a radius.
    shape: (f32, f32),
    round: bool,
}

impl Sweep<'_> {
    fn row(&mut self, p: Point, along: Point, side: Point, stretch: f32) -> u32 {
        let first = self.model.positions.len() as u32;
        let up = cross(side, along);
        let (w, h) = self.shape;
        let at = |a: f32, b: f32| [0, 1, 2].map(|k| p[k] + side[k] * a + up[k] * b);
        if self.round {
            const POINTS: [(f32, f32); 3] = [(0.0, 1.0), (-0.866, -0.5), (0.866, -0.5)];
            for (a, b) in POINTS {
                self.model.positions.push(at(a * w, b * w));
                self.model.normals.push([0, 1, 2].map(|k| side[k] * a + up[k] * b));
            }
        } else {
            // A ridge: seen from above, it looks like a line of plastic.
            self.model.positions.extend([at(0.0, 0.0), at(-w * stretch, -h), at(w * stretch, -h)]);
            let normal = |a: f32| [0, 1, 2].map(|k| side[k] * a + up[k] * 0.42);
            self.model.normals.extend([up, normal(-0.907), normal(0.907)]);
        }
        first
    }

    fn join(&self, a: u32, b: u32, indices: &mut Vec<u32>) {
        let mut face = |i: u32, j: u32| indices.extend([a + i, a + j, b + i, b + i, a + j, b + j]);
        face(1, 0);
        face(0, 2);
        if self.round {
            face(2, 1);
        }
    }
}

/// Fills in the drawing data of `model`, whose box is already set.
pub fn build(mut path: Path, use_layers: bool, model: &mut Model, options: &LoadOptions) -> Result<()> {
    options.check()?;
    // The moves that become triangles have a limit.
    let solid = |p: &Path| p.segments(|k| !k.is_travel());
    let limit = options.max_segments;
    let mut hidden: Vec<&str> = Vec::new();
    if solid(&path) > limit {
        let fine = ((model.view_size.iter().copied().fold(0.0, f64::max) / 4000.0) as f32).clamp(0.01, 0.1);
        path.reduce(options, |p| solid(p) <= limit || p.tolerance >= fine)?;
        // Then what is inside of the print and can't be seen anyway.
        for kinds in [&[Kind::Infill][..], &[Kind::SolidInfill, Kind::GapFill]] {
            if solid(&path) > limit && path.segments(|k| kinds.contains(&k)) > 0 && path.segments(|k| !k.is_travel() && !kinds.contains(&k)) > 0 {
                path.keep(|r, _| !kinds.contains(&r.kind));
                hidden.push(if kinds[0] == Kind::Infill { "Infill" } else { "Solid infill" });
            }
        }
        path.reduce(options, |p| solid(p) <= limit)?;
    }
    if path.segments(Kind::is_travel) > limit {
        path.keep(|r, _| !r.kind.is_travel());
        hidden.push("Travel");
    }
    let largest = model.view_size.iter().copied().fold(0.0, f64::max).max(1e-3);
    let radius = (largest * if options.thick { 0.006 } else { 0.0025 }) as f32;
    let print = model.print;
    let width = |r: &Run| match r.width {
        _ if !print => 2.0 * radius,
        0 => DEFAULT_WIDTH,
        w => f32::from(w) / 1000.0,
    };
    while path.area(width) > MAX_COVER * largest * largest && path.points.len() > 2 {
        options.check()?;
        path.halve();
    }
    let mut simplified = String::new();
    if path.tolerance >= 0.01 {
        simplified = format!("Simplified to {} mm", (path.tolerance * 100.0).ceil() / 100.0);
    } else if path.thinned {
        simplified = "Simplified".into();
    }
    if path.thinned && path.tolerance > 0.2 {
        simplified += ", small moves left out";
    }
    if !hidden.is_empty() {
        simplified = if simplified.is_empty() { String::new() } else { simplified + ". " } + &hidden.join(" and ") + " not drawn";
    }
    if !simplified.is_empty() {
        model.notes.push(format!("Very large file. {simplified}."));
    }

    // The steps of the slider.
    let levels = path.runs.last().map_or(0, |r| r.level) as usize;
    let printing = model.print && path.runs.iter().any(|r| !r.kind.is_travel());
    model.layers = printing && (use_layers || levels > 0);
    let layer_of = |r: &crate::path::Run| if use_layers { r.layer } else { r.level };
    let total: usize = path.points.len() - path.runs.len();
    let (first_layer, last_layer) = (path.runs.first().map_or(0, layer_of), path.runs.last().map_or(0, layer_of).max(1));
    // What comes before the first layer belongs to it.
    let first_layer = first_layer.clamp(1, last_layer);
    let (step_count, per_step) = if model.layers {
        let n = (last_layer - first_layer + 1) as usize;
        model.layer_count = n;
        let per = n.div_ceil(MAX_STEPS);
        (n.div_ceil(per), per)
    } else {
        let per = total.div_ceil(PARTS).max(1);
        (total.div_ceil(per), per)
    };
    model.steps = vec![f32::NAN; step_count];

    // One group per color.
    let origin = path.origin.unwrap_or_default();
    let move_by = [0, 1, 2].map(|k| (origin[k] - model.center[k]) as f32);
    let half_height = (model.view_size[2] / 2.0) as f32;
    let banded = |k: Kind| matches!(k, Kind::Extrusion | Kind::Cut);
    let mut groups: Vec<Option<Group>> = Vec::new();
    groups.resize_with(KINDS.len() * BANDS, || None);
    let mut done = 0usize; // moves
    let mut step = 0usize;
    // Memory for what is certain to come.
    let solid_points: usize = (0..path.runs.len()).filter(|&r| !path.runs[r].kind.is_travel()).map(|r| path.range(r).len()).sum();
    model.positions.reserve_exact(solid_points * 3);
    model.normals.reserve_exact(solid_points * 3);

    for r in 0..path.runs.len() {
        if r % 1024 == 0 {
            options.check()?;
        }
        let run = path.runs[r];
        let points = &path.points[path.range(r)];
        let at = |i: usize| [0, 1, 2].map(|k| points[i][k] + move_by[k]);
        if model.layers {
            let layer = layer_of(&run).clamp(first_layer, last_layer) - first_layer;
            step = layer as usize / per_step;
            if !run.kind.is_travel() {
                model.steps[step] = (f64::from(points[0][2]) + origin[2]) as f32;
            }
        }
        let group_of = |z: f32| {
            let band = if banded(run.kind) && half_height > 1e-4 {
                (((z + half_height) / (2.0 * half_height) * BANDS as f32) as usize).min(BANDS - 1)
            } else {
                0
            };
            run.kind as usize * BANDS + band
        };
        let mut previous: Option<u32> = None;
        let mut last_side = [1.0, 0.0, 0.0];
        let travel = run.kind.is_travel();
        let shape = if model.print {
            (width(&run) / 2.0, (f32::from(run.height) / 1000.0).max(0.02))
        } else {
            (radius, radius)
        };
        let round = !model.print;
        let mut directions = (1..points.len()).map(|i| unit(sub(points[i], points[i - 1])));
        let mut next = directions.next().flatten();
        for i in 1..points.len() {
            if i % 65536 == 0 {
                options.check()?;
            }
            if !model.layers {
                step = done / per_step;
                model.steps[step] = (f64::from(points[i][2]) + origin[2]) as f32;
            }
            done += 1;
            let along = next;
            next = directions.next().flatten();
            let (a, b) = (at(i - 1), at(i));
            let slot = group_of((a[2] + b[2]) / 2.0);
            let group = groups[slot].get_or_insert_with(|| new_group(run.kind, slot % BANDS));
            // The steps before this one are complete.
            while group.ends.len() < step {
                group.ends.push(group.indices.len() as u32);
            }
            if travel {
                let n = model.lines.len() as u32;
                model.lines.extend([a, b]);
                group.indices.extend([n, n + 1]);
                continue;
            }
            let Some(d) = along else {
                previous = None;
                continue;
            };
            let side = unit([d[1], -d[0], 0.0]).filter(|_| d[2].abs() < 0.999).unwrap_or(last_side);
            let mut sweep = Sweep { model, shape, round };
            let start = previous.take().unwrap_or_else(|| sweep.row(a, d, side, 1.0));
            // Turn the corner with one row, unless it is too sharp.
            let end = match next.filter(|e| dot(*e, d) > 0.1) {
                Some(e) => {
                    let side_after = unit([e[1], -e[0], 0.0]).filter(|_| e[2].abs() < 0.999).unwrap_or(side);
                    let middle = unit([0, 1, 2].map(|k| side[k] + side_after[k])).unwrap_or(side);
                    let along = unit([0, 1, 2].map(|k| d[k] + e[k])).unwrap_or(d);
                    let row = sweep.row(b, along, middle, 1.0 / dot(middle, side).max(0.6));
                    previous = Some(row);
                    row
                }
                None => sweep.row(b, d, side, 1.0),
            };
            sweep.join(start, end, &mut group.indices);
            last_side = side;
        }
    }
    drop(path);
    model.tube = if model.print { 0.0 } else { radius };
    // Steps that draw nothing are at the height of the one before.
    let mut height = model.steps.iter().copied().find(|z| !z.is_nan()).unwrap_or(0.0);
    for z in &mut model.steps {
        if z.is_nan() {
            *z = height;
        }
        height = *z;
    }
    model.groups = groups.into_iter().flatten().collect();
    for g in &mut model.groups {
        g.ends.resize(step_count, g.indices.len() as u32);
    }
    name_bands(&mut model.groups);
    Ok(())
}

fn new_group(kind: Kind, band: usize) -> Group {
    let t = band as f64 / (BANDS - 1) as f64;
    let color = match kind {
        Kind::Extrusion => mix(&[[62, 84, 190], [40, 150, 190], [70, 185, 110], [235, 200, 70], [240, 110, 50]], t),
        Kind::Cut => mix(&[[66, 62, 206], [30, 122, 232], [64, 200, 226]], t),
        _ => kind.color(),
    };
    Group { kind, name: kind.name(), color, indices: Vec::new(), ends: Vec::new() }
}

/// The legend shows the lowest and the highest color.
fn name_bands(groups: &mut [Group]) {
    for (kind, low, high) in [(Kind::Extrusion, "Lowest", "Highest"), (Kind::Cut, "Deepest cut", "Highest cut")] {
        let mut own: Vec<&mut Group> = groups.iter_mut().filter(|g| g.kind == kind).collect();
        let n = own.len();
        if n > 1 {
            own.iter_mut().for_each(|g| g.name = "");
            own[0].name = low;
            own[n - 1].name = high;
        }
    }
}
