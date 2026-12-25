//! Follows a program and collects its moves.

use crate::comments::Comments;
use crate::model::{Kind, LoadOptions, Result};
use crate::path::{Path, Run};
use crate::words::{bit, Line, Words, MAX_VALUE};
use std::collections::BTreeSet;
use std::f64::consts::{FRAC_PI_2, TAU};

type Vec3 = [f64; 3];
const AXES: [u8; 3] = *b"XYZ";
const CENTERS: [u8; 3] = *b"IJK";

/// Points on arcs, and repeated holes. A small file can ask for billions.
const MANY_GENERATED: u64 = 30_000_000;
const MAX_GENERATED: u64 = 60_000_000;

/// What is known about the position on an axis.
#[derive(Clone, Copy, PartialEq)]
enum Known {
    /// Not mentioned yet. Taken as zero, but no rapid move is drawn from there.
    Assumed,
    Yes,
    /// After homing, a variable, a subprogram and the like.
    Lost,
}

/// Things that the picture doesn't show.
#[derive(Default)]
pub struct Missing {
    pub variables: bool,
    pub subprograms: bool,
    pub logic: bool,
    pub rotary: bool,
    pub compensation: bool,
    pub offsets: bool,
    pub transforms: bool,
    pub lathe: bool,
    pub after_end: bool,
    pub limit: bool,
    pub codes: BTreeSet<String>,
    pub bad_arcs: u64,
    pub moves: u64,
}

#[derive(Clone, Copy)]
pub struct Bounds {
    pub lo: Vec3,
    pub hi: Vec3,
}
impl Default for Bounds {
    fn default() -> Self {
        Bounds { lo: [f64::INFINITY; 3], hi: [f64::NEG_INFINITY; 3] }
    }
}
impl Bounds {
    pub fn add(&mut self, p: Vec3) {
        for k in 0..3 {
            self.lo[k] = self.lo[k].min(p[k]);
            self.hi[k] = self.hi[k].max(p[k]);
        }
    }
    pub fn join(&mut self, other: &Bounds) {
        if !other.is_empty() {
            self.add(other.lo);
            self.add(other.hi);
        }
    }
    pub fn is_empty(&self) -> bool {
        self.lo[0] > self.hi[0]
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Motion {
    None,
    Rapid,
    Line,
    /// Clockwise or not.
    Arc(bool),
    Cycle,
}

#[derive(Default)]
struct Cycle {
    /// Program coordinates.
    z: Option<f64>,
    r: Option<f64>,
    initial: f64,
}

pub struct Interpreter<'a> {
    options: &'a LoadOptions<'a>,
    print: bool,
    pub path: Path,
    pub comments: Comments,
    pub missing: Missing,
    /// By kind of move.
    pub bounds: [Bounds; 20],
    pub inch: Option<bool>,
    /// Extruded millimeters.
    pub filament: f64,
    pub volumetric: bool,

    words: Words,
    /// Where the tool is, in the coordinates of the picture.
    position: Vec3,
    known: [Known; 3],
    /// Picture = program + shift. From G92 and G52.
    shift: Vec3,
    local: Vec3,
    relative: bool,
    absolute_centers: bool,
    plane: usize,
    motion: Motion,
    cycle: Cycle,
    /// What G80 goes back to.
    before_cycle: Motion,
    /// G99: back to R instead of the first height.
    return_to_r: bool,
    offset: Option<u16>,
    suspended: bool,
    in_sub: bool,
    pub ended: bool,
    /// M3 or M4 was used; and it is off, or its power is 0.
    had_spindle: bool,
    spindle_off: bool,
    power: Option<f64>,
    e: f64,
    e_relative: bool,
    e_net: f64,
    e_most: f64,
    level: u32,
    level_z: Option<f64>,
    last_level_z: f64,
    pub generated: u64,
    rotary: [f64; 3],
}

fn code_name(g: u16) -> String {
    if g.is_multiple_of(10) {
        format!("G{}", g / 10)
    } else {
        format!("G{}.{}", g / 10, g % 10)
    }
}

impl<'a> Interpreter<'a> {
    pub fn new(print: bool, options: &'a LoadOptions<'a>) -> Self {
        Interpreter {
            options,
            print,
            path: Path::default(),
            comments: Comments::default(),
            missing: Missing::default(),
            bounds: [Bounds::default(); 20],
            inch: None,
            filament: 0.0,
            volumetric: false,
            words: Words::default(),
            position: [0.0; 3],
            known: [Known::Assumed; 3],
            shift: [0.0; 3],
            local: [0.0; 3],
            relative: false,
            absolute_centers: false,
            plane: 2,
            motion: Motion::None,
            cycle: Cycle::default(),
            before_cycle: Motion::None,
            return_to_r: false,
            offset: None,
            suspended: false,
            in_sub: false,
            ended: false,
            had_spindle: false,
            spindle_off: false,
            power: None,
            e: 0.0,
            e_relative: false,
            e_net: 0.0,
            e_most: 0.0,
            level: 0,
            level_z: None,
            last_level_z: 0.0,
            generated: 0,
            rotary: [0.0; 3],
        }
    }

    /// Returns `false` when nothing after this line matters.
    pub fn line(&mut self, line: &[u8]) -> Result<bool> {
        let mut words = std::mem::take(&mut self.words);
        let (print, comments) = (self.print, &mut self.comments);
        let kind = words.read(line, &mut |text, _| {
            if print {
                comments.read(text);
            }
        });
        let go_on = match kind {
            Line::Empty => true,
            Line::Named(name) => {
                self.named(name);
                true
            }
            Line::Program(rest) => {
                self.program(rest);
                true
            }
            Line::Words if self.in_sub => true,
            Line::Words => self.block(&words)?,
        };
        self.words = words;
        if self.path.is_full(self.options) {
            let limit = self.options.max_points;
            self.path.reduce(self.options, |p| p.points.len() <= limit / 2 && p.runs.len() <= limit / 6)?;
        }
        Ok(go_on)
    }

    fn lose(&mut self) {
        self.known = [Known::Lost; 3];
    }

    /// Lines with a name instead of G and M codes.
    fn named(&mut self, text: &[u8]) {
        if self.print || self.in_sub || self.ended {
            return; // macros of Klipper and others
        }
        let n = text.iter().position(|c| !(c.is_ascii_alphanumeric() || *c == b'_')).unwrap_or(text.len());
        let name = String::from_utf8_lossy(&text[..n.min(24)]).to_ascii_uppercase();
        let has_values = text[n..].iter().any(|c| c.is_ascii_digit());
        match &name[..] {
            "IF" | "WHILE" | "FOR" | "REPEAT" | "GOTO" | "GOTOF" | "GOTOB" | "ELSE" | "ELSEIF" | "ENDIF" | "ENDWHILE" | "ENDFOR"
            | "LOOP" | "ENDLOOP" | "UNTIL" | "CASE" | "DO" | "END" | "THEN" => self.missing.logic = true,
            _ if name.starts_with("END") || name.starts_with("DO") && n <= 3 => self.missing.logic = true,
            "TRANS" | "ATRANS" | "ROT" | "AROT" | "SCALE" | "ASCALE" | "MIRROR" | "AMIRROR" => {
                self.suspended = has_values || (self.suspended && name.starts_with('A'));
                self.missing.transforms |= self.suspended;
                self.lose();
            }
            "CALL" | "MCALL" | "PROC" | "EXTERN" => {
                self.missing.subprograms = true;
                self.lose();
            }
            // Settings that don't move anything.
            "DIAMOF" | "SOFT" | "BRISK" | "FFWON" | "FFWOF" | "COMPOF" | "COMPON" | "COMPCAD" | "COMPCURV" | "ORIWKS" | "ORIMKS" | "TRAFOOF"
            | "SUPA" | "MSG" | "DEF" | "WORKPIECE" | "STOPRE" | "UPATH" | "SPATH" | "CFTCP" | "CFC" | "CFIN" | "NORM" | "KONT" | "TOOL"
            | "SETMS" | "FGROUP" | "CUTVIEW" | "GROUP_BEGIN" | "GROUP_END" => {}
            _ => self.unknown(name),
        }
    }

    /// Something that may move the tool, but it isn't known how.
    fn unknown(&mut self, name: String) {
        if self.missing.codes.len() < 100 {
            self.missing.codes.insert(name);
        }
        self.lose();
    }

    /// Lines that start with O. LinuxCNC uses them for its program flow.
    fn program(&mut self, rest: &[u8]) {
        let n = rest.iter().position(|c| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
        let word = rest[..n.min(12)].to_ascii_lowercase();
        match &word[..] {
            b"sub" => (self.in_sub, self.missing.subprograms) = (true, true),
            b"endsub" => self.in_sub = false,
            b"call" => {
                self.missing.subprograms = true;
                self.lose();
            }
            b"if" | b"else" | b"elseif" | b"endif" | b"while" | b"endwhile" | b"do" | b"repeat" | b"endrepeat" | b"break" | b"continue"
            | b"return" => self.missing.logic = true,
            _ => {}
        }
    }

    fn block(&mut self, w: &Words) -> Result<bool> {
        let axis_words = bit(b'X') | bit(b'Y') | bit(b'Z');
        let centers = bit(b'I') | bit(b'J') | bit(b'K');
        if self.ended {
            let moves = (w.has & axis_words != 0) && w.g_codes().iter().any(|g| *g <= 30) || w.has & axis_words != 0 && w.g_count == 0;
            self.missing.after_end |= moves;
            return Ok(!moves);
        }
        if w.variable && w.has | w.bad == 0 {
            self.missing.variables |= !self.print;
            return Ok(true);
        }
        let print = self.print;
        // Commands that use the axis words for something else.
        let mut other = 0u16;
        let mut motion_here = false;
        let mut new_cycle = false;
        for &g in w.g_codes() {
            match g {
                0 => (self.motion, motion_here) = (Motion::Rapid, true),
                10 => (self.motion, motion_here) = (Motion::Line, true),
                20 | 30 => (self.motion, motion_here) = (Motion::Arc(g == 20), true),
                170 | 180 | 190 => self.plane = [2, 1, 0][usize::from(g / 10 - 17)],
                200 => self.inch = Some(true),
                210 => self.inch = Some(false),
                // Fanuc writes G4 X1.5 for a pause, and G10 changes a table.
                40 | 100 | 110 => other = g,
                280 | 300 | 281 | 301 | 520 | 530 | 531 | 920 | 921 | 922 | 923 => other = g,
                900 => self.relative = false,
                910 => self.relative = true,
                901 => self.absolute_centers = true,
                911 => self.absolute_centers = false,
                _ if print => match g {
                    // Probing, tool changes, parking and the like.
                    50 => {
                        self.missing.codes.insert("G5".into());
                        other = g;
                    }
                    _ => other = g,
                },
                730 | 740 | 760 | 810..=890 if g % 10 == 0 => {
                    if self.motion != Motion::Cycle {
                        (new_cycle, self.before_cycle) = (true, self.motion);
                    }
                    (self.motion, motion_here) = (Motion::Cycle, true);
                }
                // A G0 on the same line stays, on either side of the G80.
                800 if self.motion == Motion::Cycle => self.motion = self.before_cycle,
                800 => {}
                980 => self.return_to_r = false,
                990 => self.return_to_r = true,
                330 | 331 => (self.motion, motion_here) = (Motion::Line, true),
                310 | 382..=385 => {
                    other = g;
                    self.lose();
                }
                410 | 420 | 411 | 421 => self.missing.compensation = true,
                540..=599 => {
                    self.missing.offsets |= self.offset.is_some_and(|o| o != g);
                    self.offset = Some(g);
                }
                680 | 681 | 682 | 510 | 511 | 160 | 120 | 121 | 70 | 71 if self.is_transform(g, w) => {
                    self.suspended = true;
                    self.missing.transforms = true;
                    self.lose();
                    other = g;
                }
                690 | 691 | 500 | 501 | 150 | 130 | 131 => {
                    if self.suspended {
                        self.suspended = false;
                        self.lose();
                    }
                    other = if g == 690 || g == 150 { other } else { g };
                }
                // A constant cutting speed: X is a diameter.
                960 => self.missing.lathe = true,
                650 | 660 | 661 => {
                    self.missing.subprograms = true;
                    other = g;
                    self.lose();
                }
                // Inches and millimeters on Siemens controls. On a lathe, they are
                // cycles, and need more words.
                700 | 710 if w.has & (bit(b'P') | bit(b'Q') | bit(b'R') | bit(b'U') | bit(b'W') | bit(b'D')) == 0 => self.inch = Some(g == 700),
                700 | 710 | 720 | 750 | 780 | 790 | 70 | 71 => {
                    self.missing.lathe = true;
                    other = g;
                    self.lose();
                }
                50 | 51 | 52 | 53 | 60 | 61 | 62 | 63 | 120 | 121 => {
                    // Without a place to go, G5.1 and G6 are only settings.
                    if w.has & axis_words != 0 || g >= 120 {
                        self.unknown(code_name(g));
                        other = g;
                    }
                }
                // Feed modes, tool length, cutter side, precision and others.
                80 | 90 | 400 | 401 | 430 | 431 | 432 | 440 | 490 | 610 | 611 | 640 | 641 | 642 | 670 | 930 | 940 | 950 | 970
                | 600..=609 | 620 | 630 | 450 | 451 | 220 | 230 | 250 | 260 | 270 | 480 | 477 | 1870 => {}
                _ => self.unknown(code_name(g)),
            }
        }
        let mut end = false;
        for &m in w.m_codes() {
            match m {
                820 => self.e_relative = false,
                830 => self.e_relative = true,
                2000 if print => self.volumetric = w.get(b'D').is_some_and(|d| d > 0.0),
                _ if print => other = 1,
                20 | 300 | 990 => end = true,
                30 | 40 => (self.had_spindle, self.spindle_off) = (true, false),
                50 => self.spindle_off = true,
                970 | 980 => {
                    self.missing.subprograms = true;
                    other = 1;
                    self.lose();
                }
                _ => {}
            }
        }
        if let Some(s) = w.get(b'S') {
            self.power = Some(s);
        }
        if !print {
            for (i, axis) in b"ABC".iter().copied().enumerate() {
                if let Some(v) = w.get(axis) {
                    self.missing.rotary |= v != self.rotary[i];
                    self.rotary[i] = v;
                }
            }
            // More axes, or distances on a lathe.
            if other == 0 && w.has & (bit(b'U') | bit(b'V') | bit(b'W')) != 0 {
                self.unknown("U, V, W".into());
            }
            if w.bad & (axis_words | centers | bit(b'R')) != 0 && w.variable {
                self.missing.variables = true;
            }
        }

        if other != 0 {
            self.special(other, w);
        } else if (w.has | w.bad) & axis_words != 0 || (motion_here && self.motion != Motion::Rapid) || (print && w.has & bit(b'E') != 0) || (self.motion == Motion::Cycle && w.has & bit(b'R') != 0) || (!print && matches!(self.motion, Motion::Arc(_)) && w.has & centers != 0) {
            self.travel(w, new_cycle)?;
        }
        self.ended = end;
        Ok(self.generated < MAX_GENERATED || {
            self.missing.limit = true;
            false
        })
    }

    /// G7 and G12 mean different things on different machines.
    fn is_transform(&self, g: u16, w: &Words) -> bool {
        match g {
            160 | 680 | 681 | 682 | 510 | 511 => true,
            120 | 121 => w.has & !bit(b'N') == 0, // polar coordinates on a lathe
            _ => false,
        }
    }

    fn unit(&self) -> f64 {
        if self.inch == Some(true) {
            25.4
        } else {
            1.0
        }
    }

    /// Homing, pauses, and changes of the coordinates.
    fn special(&mut self, g: u16, w: &Words) {
        let unit = self.unit();
        let named = w.has | w.bad;
        let any = AXES.iter().any(|&a| named & bit(a) != 0);
        match g {
            280 | 300 => {
                for k in 0..3 {
                    if !any || named & bit(AXES[k]) != 0 {
                        self.known[k] = if self.print { Known::Yes } else { Known::Lost };
                        if self.print {
                            self.position[k] = 0.0;
                            self.shift[k] = 0.0;
                        }
                    }
                }
            }
            530 | 531 => (0..3).filter(|&k| named & bit(AXES[k]) != 0).for_each(|k| self.known[k] = Known::Lost),
            520 => {
                for k in 0..3 {
                    if let Some(v) = w.get(AXES[k]) {
                        self.local[k] = v * unit;
                    }
                }
            }
            920 => {
                if let Some(v) = w.get(b'E').filter(|v| v.abs() < 1e9) {
                    self.e = v * unit;
                } else if self.print && !any {
                    self.e = 0.0;
                }
                for k in 0..3 {
                    let value = w.get(AXES[k]).or((self.print && named & (bit(b'E') | bit(AXES[k])) == 0 && !any).then_some(0.0));
                    let Some(v) = value.map(|v| v * unit) else { continue };
                    if self.known[k] == Known::Yes {
                        self.shift[k] = self.position[k] - v - self.local[k];
                    } else {
                        self.shift[k] = 0.0;
                        self.position[k] = v + self.local[k];
                        self.known[k] = Known::Yes;
                    }
                }
            }
            921 | 922 => self.shift = [0.0; 3],
            _ => {}
        }
    }

    fn travel(&mut self, w: &Words, new_cycle: bool) -> Result<()> {
        if self.motion == Motion::Cycle {
            return self.drill(w, new_cycle);
        }
        if self.motion == Motion::None {
            return Ok(()); // no G0 or G1 yet: these aren't moves
        }
        let unit = self.unit();
        let from = self.position;
        let mut to = from;
        let mut known = self.known;
        for k in 0..3 {
            if let Some(v) = w.get(AXES[k]) {
                if self.relative {
                    to[k] += v * unit;
                    if known[k] == Known::Assumed {
                        known[k] = Known::Yes;
                    }
                } else {
                    to[k] = v * unit + self.shift[k] + self.local[k];
                    known[k] = Known::Yes;
                }
                if to[k].abs() > MAX_VALUE * 30.0 {
                    (to[k], known[k]) = (from[k], Known::Lost);
                }
            } else if w.bad & bit(AXES[k]) != 0 {
                known[k] = Known::Lost;
            }
        }
        let before = std::mem::replace(&mut self.known, known);
        self.position = to;
        let kind = self.kind_of_move(w, from, to);
        // A move can only be drawn when both of its ends are known.
        if self.suspended || before.contains(&Known::Lost) || known.contains(&Known::Lost) {
            self.missing.moves += u64::from(from != to);
            if self.suspended {
                self.lose();
            }
            return Ok(());
        }
        if matches!(self.motion, Motion::Arc(_)) && w.bad & (bit(b'I') | bit(b'J') | bit(b'K') | bit(b'R')) != 0 {
            self.missing.moves += 1; // the end is known, but not the way
            return Ok(());
        }
        let assumed = (0..3).any(|k| before[k] == Known::Assumed && known[k] == Known::Yes);
        if let Motion::Arc(clockwise) = self.motion {
            if self.arc(w, from, to, clockwise, kind)? {
                return Ok(());
            }
        }
        if from != to && !(kind.is_travel() && assumed) {
            self.segment(from, to, kind);
        }
        Ok(())
    }

    fn kind_of_move(&mut self, w: &Words, from: Vec3, to: Vec3) -> Kind {
        if self.print {
            let mut extrudes = false;
            if let Some(v) = w.get(b'E').map(|v| v * self.unit()).filter(|v| v.abs() < 1e9) {
                // G91 also makes E relative. M83 stays when G90 comes back.
                let delta = if self.e_relative || self.relative { v } else { v - self.e };
                self.e += delta;
                self.e_net += delta;
                if self.e_net > self.e_most {
                    self.filament += self.e_net - self.e_most;
                    self.e_most = self.e_net;
                }
                extrudes = delta > 1e-7;
            }
            let arc = matches!(self.motion, Motion::Arc(_));
            if !extrudes || (from == to && !arc) {
                return Kind::Travel;
            }
            if self.level_z.is_none_or(|z| (z - to[2]).abs() > 0.02) {
                self.last_level_z = self.level_z.filter(|&z| z < to[2]).unwrap_or(0.0);
                self.level_z = Some(to[2]);
                self.level += 1;
            }
            return self.comments.feature.unwrap_or(Kind::Extrusion);
        }
        let off = self.had_spindle && (self.spindle_off || self.power == Some(0.0));
        if self.motion == Motion::Rapid || off {
            Kind::Rapid
        } else {
            Kind::Cut
        }
    }

    fn segment(&mut self, from: Vec3, to: Vec3, kind: Kind) {
        let bounds = &mut self.bounds[kind as usize];
        bounds.add(from);
        bounds.add(to);
        self.push(from, to, kind);
    }

    fn push(&mut self, from: Vec3, to: Vec3, kind: Kind) {
        let mut run = Run { start: 0, layer: self.comments.layer, level: self.level, width: 0, height: 0, kind };
        if self.print && kind != Kind::Travel {
            let micro = |v: f64| (v * 1000.0) as u16;
            let step = to[2] - self.last_level_z;
            run.width = micro(self.comments.width.unwrap_or(0.0));
            run.height = micro(self.comments.height.unwrap_or(if step > 0.03 && step < 0.8 { step } else { 0.2 }));
            let low = to[2] - f64::from(run.height) / 1000.0;
            let bounds = &mut self.bounds[kind as usize];
            bounds.lo[2] = bounds.lo[2].min(low);
            if self.comments.width.is_some() {
                let half = f64::from(run.width) / 2000.0;
                for p in [from, to] {
                    bounds.add([p[0] - half, p[1] - half, p[2]]);
                    bounds.add([p[0] + half, p[1] + half, p[2]]);
                }
            }
        }
        self.path.add(from, to, run);
    }

    /// Returns `false` when it isn't an arc after all.
    fn arc(&mut self, w: &Words, from: Vec3, to: Vec3, clockwise: bool, kind: Kind) -> Result<bool> {
        // Two axes in the plane, so that a right turn is clockwise, and the third.
        let (a, b, c) = [(1, 2, 0), (2, 0, 1), (0, 1, 2)][self.plane];
        let unit = self.unit();
        let mut center = [from[a], from[b]];
        let sign = if clockwise { -1.0 } else { 1.0 };
        let has_center = w.has & (bit(CENTERS[a]) | bit(CENTERS[b])) != 0;
        if let (Some(r), false) = (w.get(b'R').map(|r| r * unit), has_center) {
            let (dx, dy) = (to[a] - from[a], to[b] - from[b]);
            let chord = dx.hypot(dy);
            if chord < 1e-9 || r == 0.0 || chord > 2.0 * r.abs() * 1.002 + 0.01 {
                self.missing.bad_arcs += 1;
                return Ok(false);
            }
            let h = (r * r - chord * chord / 4.0).max(0.0).sqrt() * sign * r.signum();
            center = [(from[a] + to[a]) / 2.0 - dy / chord * h, (from[b] + to[b]) / 2.0 + dx / chord * h];
        } else if has_center {
            for (i, k) in [(0, a), (1, b)] {
                if let Some(v) = w.get(CENTERS[k]) {
                    center[i] = v * unit + if self.absolute_centers { self.shift[k] + self.local[k] } else { center[i] };
                }
            }
        } else {
            if from != to {
                self.missing.bad_arcs += 1;
            }
            return Ok(false);
        }
        let (r0, r1) = ((from[a] - center[0]).hypot(from[b] - center[1]), (to[a] - center[0]).hypot(to[b] - center[1]));
        if !(r0 > 1e-9 && r0 < MAX_VALUE * 30.0 && r1.is_finite()) {
            self.missing.bad_arcs += 1;
            return Ok(false);
        }
        if (r0 - r1).abs() > 0.05 + r0 * 0.02 {
            self.missing.bad_arcs += 1; // the center or the end is wrong
        }
        let start = (from[b] - center[1]).atan2(from[a] - center[0]);
        let same = (from[a] - to[a]).abs() < 1e-6 && (from[b] - to[b]).abs() < 1e-6;
        let mut sweep = ((to[b] - center[1]).atan2(to[a] - center[0]) - start) * sign;
        if same {
            sweep = TAU;
        } else {
            sweep = sweep.rem_euclid(TAU);
            if sweep < 1e-9 {
                sweep = TAU;
            }
        }
        // LinuxCNC: P is the number of turns.
        let turns = if self.print { 1.0 } else { w.get(b'P').filter(|p| *p >= 1.0).unwrap_or(1.0).floor().min(1000.0) };
        let coarse = self.generated > MANY_GENERATED;
        self.path.thinned |= coarse;
        let angle = (sweep + (turns - 1.0) * TAU) * if coarse { sweep / (sweep + (turns - 1.0) * TAU) } else { 1.0 };
        let radius = r0.max(r1);
        let step = if coarse { TAU / 8.0 } else { (2.0 * (1.0 - (0.01 / radius).min(0.5)).acos()).clamp(TAU / 360.0, TAU / 16.0) };
        let n = (angle / step).ceil().max(1.0) as u32;
        self.generated += u64::from(n);

        let point = |t: f64| {
            let (r, at) = (r0 + (r1 - r0) * t, start + angle * sign * t);
            let mut p = [0.0; 3];
            (p[a], p[b], p[c]) = (center[0] + r * at.cos(), center[1] + r * at.sin(), from[c] + (to[c] - from[c]) * t);
            p
        };
        let bounds = &mut self.bounds[kind as usize];
        bounds.add(from);
        bounds.add(to);
        // Where it goes farthest left, right, up and down.
        let (first, last) = if clockwise { (start - angle, start) } else { (start, start + angle) };
        let mut quarter = (first / FRAC_PI_2).ceil();
        for _ in 0..4 {
            if quarter * FRAC_PI_2 <= last {
                bounds.add(point(((quarter * FRAC_PI_2 - start) * sign / angle).clamp(0.0, 1.0)));
            }
            quarter += 1.0;
        }
        let mut previous = from;
        for i in 1..=n {
            let next = if i == n { to } else { point(f64::from(i) / f64::from(n)) };
            self.push(previous, next, kind);
            previous = next;
        }
        self.path.moves -= u64::from(n - 1); // it is one move
        Ok(true)
    }

    /// Canned cycles, G73 to G89. Each hole is one line, without the pecks.
    fn drill(&mut self, w: &Words, new_cycle: bool) -> Result<()> {
        let unit = self.unit();
        // The axis of the tool, and the two others.
        let (a, b, c) = [(1, 2, 0), (2, 0, 1), (0, 1, 2)][self.plane];
        if new_cycle {
            self.cycle = Cycle { z: None, r: None, initial: self.position[c] };
        }
        if w.bad & (bit(b'X') | bit(b'Y') | bit(b'Z') | bit(b'R')) != 0 {
            self.lose();
        }
        if let Some(v) = w.get(AXES[c]) {
            self.cycle.z = Some(v * unit);
        }
        if let Some(v) = w.get(b'R') {
            self.cycle.r = Some(v * unit);
        }
        if w.bad & (bit(AXES[c]) | bit(b'R')) != 0 {
            self.cycle.z = None; // not the depth of the hole before
        }
        let shift = self.shift[c] + self.local[c];
        let start = self.cycle.initial;
        let r = match self.cycle.r {
            Some(r) if self.relative => start + r,
            Some(r) => r + shift,
            None => start,
        };
        let z = match self.cycle.z {
            Some(z) if self.relative => r + z,
            Some(z) => z + shift,
            None => {
                self.missing.moves += 1;
                return Ok(());
            }
        };
        let repeat = w.get(b'L').or(w.get(b'K').filter(|_| self.plane == 2)).unwrap_or(1.0);
        let repeat = if self.relative { repeat.clamp(0.0, 100_000.0) as u64 } else { u64::from(repeat >= 1.0) };
        for _ in 0..repeat {
            let mut to = self.position;
            for k in [a, b] {
                if let Some(v) = w.get(AXES[k]) {
                    if self.relative {
                        to[k] += v * unit;
                    } else {
                        to[k] = v * unit + self.shift[k] + self.local[k];
                        self.known[k] = Known::Yes;
                    }
                }
            }
            let before = self.position;
            let lost = self.suspended || self.known[a] == Known::Lost || self.known[b] == Known::Lost;
            let height_known = self.known[c] == Known::Yes;
            if lost || to.iter().any(|v| v.abs() > MAX_VALUE * 30.0) {
                self.missing.moves += 1;
                return Ok(());
            }
            self.generated += 4;
            let at = |h: f64| {
                let mut p = to;
                p[c] = h;
                p
            };
            // Over to the hole, never below R.
            let mut over = before;
            if height_known {
                if before[c] < r {
                    over[c] = r;
                    self.segment(before, over, Kind::Rapid);
                }
                if over != at(over[c]) {
                    self.segment(over, at(over[c]), Kind::Rapid);
                }
                if over[c] != r {
                    self.segment(at(over[c]), at(r), Kind::Rapid);
                }
            }
            if r != z {
                self.segment(at(r), at(z), Kind::Drill);
            }
            let top = if self.return_to_r || !height_known { r } else { start.max(r) };
            if top != r {
                self.segment(at(r), at(top), Kind::Rapid);
            }
            self.position = at(top);
            self.known[c] = Known::Yes;
            if self.path.is_full(self.options) || self.generated > MAX_GENERATED {
                break;
            }
        }
        Ok(())
    }
}
