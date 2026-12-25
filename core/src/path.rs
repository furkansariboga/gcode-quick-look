//! The moves of a program, kept small. When there are too many, they are
//! simplified while the file is still being read, so memory has a limit.

use crate::model::{Kind, LoadOptions, Result};

pub type Point = [f32; 3];

/// Connected moves of one kind.
#[derive(Clone, Copy, Debug)]
pub struct Run {
    pub start: u32,
    /// By comments in the file, and by height.
    pub layer: u32,
    pub level: u32,
    /// Micrometers. 0: unknown.
    pub width: u16,
    pub height: u16,
    pub kind: Kind,
}

#[derive(Default)]
pub struct Path {
    /// Relative to `origin`.
    pub points: Vec<Point>,
    pub runs: Vec<Run>,
    pub origin: Option<[f64; 3]>,
    /// No point is farther than this from where it was. 0: nothing was changed.
    pub tolerance: f32,
    /// Small moves were left out, because there were too many.
    pub thinned: bool,
    pub moves: u64,
    /// Millimeters of cutting or printing, before anything was simplified.
    pub length: f64,
}

fn distance(a: Point, b: Point) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// From p to the line segment a-b.
fn deviation(p: Point, a: Point, b: Point) -> f32 {
    let d = [0, 1, 2].map(|k| b[k] - a[k]);
    let length = d.iter().map(|c| c * c).sum::<f32>();
    let t = if length > 0.0 { ((0..3).map(|k| (p[k] - a[k]) * d[k]).sum::<f32>() / length).clamp(0.0, 1.0) } else { 0.0 };
    distance(p, [0, 1, 2].map(|k| a[k] + d[k] * t))
}

impl Path {
    pub fn relative(&mut self, p: [f64; 3]) -> Point {
        let o = *self.origin.get_or_insert(p);
        [0, 1, 2].map(|k| (p[k] - o[k]) as f32)
    }

    /// `run.start` is ignored.
    pub fn add(&mut self, a: [f64; 3], b: [f64; 3], run: Run) {
        if !run.kind.is_travel() {
            self.length += (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f64>().sqrt();
        }
        let (a, b) = (self.relative(a), self.relative(b));
        self.moves += 1;
        if let (Some(last), Some(end)) = (self.runs.last(), self.points.last()) {
            let same = last.kind == run.kind && last.layer == run.layer && last.level == run.level;
            if same && last.width == run.width && last.height == run.height && *end == a {
                self.points.push(b);
                return;
            }
        }
        self.runs.push(Run { start: self.points.len() as u32, ..run });
        self.points.extend([a, b]);
    }

    pub fn range(&self, run: usize) -> std::ops::Range<usize> {
        self.runs[run].start as usize..self.runs.get(run + 1).map_or(self.points.len(), |r| r.start as usize)
    }

    pub fn is_full(&self, options: &LoadOptions) -> bool {
        self.points.len() > options.max_points || self.runs.len() > options.max_points / 3
    }

    /// The moves that `wanted` accepts.
    pub fn segments(&self, wanted: impl Fn(Kind) -> bool) -> usize {
        (0..self.runs.len()).filter(|&r| wanted(self.runs[r].kind)).map(|r| self.range(r).len() - 1).sum()
    }

    fn extent(&self) -> f32 {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in &self.points {
            for k in 0..3 {
                (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]));
            }
        }
        (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f32::max)
    }

    /// Simplifies until `enough`. Always ends.
    pub fn reduce(&mut self, options: &LoadOptions, enough: impl Fn(&Path) -> bool) -> Result<()> {
        let extent = self.extent();
        let limit = (extent / 100.0).max(1e-3);
        // Too small to be seen, so there is no need to try less.
        let least = (extent * 1e-5).max(0.004);
        while !enough(self) {
            if self.tolerance < limit {
                self.tolerance = (self.tolerance * 2.0).max(least);
                self.simplify(options)?;
            } else {
                // A program of nothing but large moves.
                self.halve();
            }
        }
        Ok(())
    }

    /// Leaves out every second run, or the end of the last one.
    pub fn halve(&mut self) {
        self.thinned = true;
        if self.runs.len() <= 2 {
            let one = usize::from(self.runs.len() == 2 && self.runs[0].kind.is_travel());
            let mut n = 0;
            self.keep(|_, _| {
                n += 1;
                n - 1 == one
            });
            self.points.truncate((self.points.len() / 2).max(2));
            return;
        }
        // Often every second run is travel, so these are counted on their own.
        let mut n = [0; 2];
        self.keep(|r, _| {
            let n = &mut n[usize::from(r.kind.is_travel())];
            *n += 1;
            *n % 2 == 1
        });
    }

    /// The area of all moves but travel, for lines as wide as `width` says.
    pub fn area(&self, width: impl Fn(&Run) -> f32) -> f64 {
        let length = |r| self.points[self.range(r)].windows(2).map(|p| f64::from(distance(p[0], p[1]))).sum::<f64>();
        (0..self.runs.len()).filter(|&r| !self.runs[r].kind.is_travel()).map(|r| length(r) * f64::from(width(&self.runs[r]))).sum()
    }

    /// Keeps the runs that `wanted` accepts.
    pub fn keep(&mut self, mut wanted: impl FnMut(&Run, &[Point]) -> bool) {
        let (mut to, mut kept) = (0, 0);
        for r in 0..self.runs.len() {
            let range = self.range(r);
            if wanted(&self.runs[r], &self.points[range.clone()]) {
                let start = to;
                to += range.len();
                self.points.copy_within(range, start);
                // `range` looks at the next run, so this one can change.
                self.runs[kept] = Run { start: start as u32, ..self.runs[r] };
                kept += 1;
            }
        }
        self.runs.truncate(kept);
        self.points.truncate(to);
    }

    fn simplify(&mut self, options: &LoadOptions) -> Result<()> {
        const PART: usize = 1024; // limits the time for a long run
        // After this many points were looked at, a part is cut in the middle, not
        // at the worst point. Else a jagged path needs a time that is quadratic.
        const MAX_WORK: usize = PART * 32;
        let tolerance = self.tolerance;
        let mut keep = vec![false; self.points.len()];
        let mut stack = Vec::new();
        for r in 0..self.runs.len() {
            if r % 4096 == 0 {
                options.check()?;
            }
            let range = self.range(r);
            let mut from = range.start;
            keep[from] = true;
            while from + 1 < range.end {
                let to = (from + PART).min(range.end - 1);
                keep[to] = true;
                stack.push((from, to));
                let mut work = 0;
                while let Some((a, b)) = stack.pop() {
                    let (mut worst, mut at) = (tolerance, 0);
                    for i in a + 1..b {
                        let d = deviation(self.points[i], self.points[a], self.points[b]);
                        if d > worst {
                            (worst, at) = (d, i);
                        }
                    }
                    work += b - a;
                    if at > 0 {
                        if work > MAX_WORK {
                            at = a + (b - a) / 2;
                        }
                        keep[at] = true;
                        stack.extend([(a, at), (at, b)]);
                    }
                }
                from = to;
                options.check()?;
            }
        }
        // Remove the points, and the runs that are too small to be seen. But when
        // all are small, such as holes far from each other, `reduce` thins them out.
        let small = |path: &Path, r: usize| {
            let range = path.range(r);
            let first = path.points[range.start];
            path.points[range].iter().all(|&p| distance(p, first) < tolerance)
        };
        let all_small = (0..self.runs.len()).all(|r| small(self, r));
        let (mut to, mut kept) = (0, 0);
        for r in 0..self.runs.len() {
            let range = self.range(r);
            if !all_small && small(self, r) {
                self.thinned = true;
                continue;
            }
            let start = to;
            for i in range {
                if keep[i] {
                    self.points[to] = self.points[i];
                    to += 1;
                }
            }
            self.runs[kept] = Run { start: start as u32, ..self.runs[r] };
            kept += 1;
        }
        self.runs.truncate(kept);
        self.points.truncate(to);
        Ok(())
    }
}
