use std::borrow::Cow;
use std::fmt;
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Cancelled,
    /// A sentence for the user.
    Message(Cow<'static, str>),
}
pub type Result<T> = std::result::Result<T, Error>;

impl From<&'static str> for Error {
    fn from(s: &'static str) -> Self {
        Error::Message(Cow::Borrowed(s))
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Cancelled => f.write_str("Cancelled"),
            Error::Message(m) => f.write_str(m),
        }
    }
}
impl std::error::Error for Error {}

/// What a move is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    OuterWall,
    InnerWall,
    Overhang,
    TopSurface,
    BottomSurface,
    SolidInfill,
    Infill,
    Bridge,
    GapFill,
    Ironing,
    Support,
    Interface,
    Skirt,
    Tower,
    /// Start code, purging, and what the slicer names in its own way.
    Other,
    /// Extrusion in a file that doesn't name its features.
    Extrusion,
    Travel,
    Cut,
    Drill,
    Rapid,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::OuterWall => "Outer wall",
            Kind::InnerWall => "Inner wall",
            Kind::Overhang => "Overhang wall",
            Kind::TopSurface => "Top surface",
            Kind::BottomSurface => "Bottom surface",
            Kind::SolidInfill => "Solid infill",
            Kind::Infill => "Infill",
            Kind::Bridge => "Bridge",
            Kind::GapFill => "Gap fill",
            Kind::Ironing => "Ironing",
            Kind::Support => "Support",
            Kind::Interface => "Support interface",
            Kind::Skirt => "Skirt, brim, raft",
            Kind::Tower => "Prime tower",
            Kind::Other => "Other",
            Kind::Extrusion => "Extrusion",
            Kind::Travel => "Travel",
            Kind::Cut => "Cut",
            Kind::Drill => "Drilling",
            Kind::Rapid => "Rapid",
        }
    }
    pub fn color(self) -> [u8; 3] {
        match self {
            Kind::OuterWall => [46, 150, 210],
            Kind::InnerWall => [140, 206, 236],
            Kind::Overhang => [226, 74, 130],
            Kind::TopSurface => [250, 176, 52],
            Kind::BottomSurface => [180, 122, 60],
            Kind::SolidInfill => [218, 150, 98],
            Kind::Infill => [128, 114, 200],
            Kind::Bridge => [232, 92, 72],
            Kind::GapFill => [214, 216, 226],
            Kind::Ironing => [255, 216, 140],
            Kind::Support => [136, 172, 112],
            Kind::Interface => [78, 124, 84],
            Kind::Skirt => [112, 124, 138],
            Kind::Tower => [192, 170, 150],
            Kind::Other => [158, 168, 182],
            Kind::Extrusion => [46, 150, 210],
            Kind::Travel => [196, 92, 196],
            Kind::Cut => [40, 122, 224],
            Kind::Drill => [205, 60, 170],
            Kind::Rapid => [245, 124, 40],
        }
    }
    /// Drawn as thin lines, and the user can hide them.
    pub fn is_travel(self) -> bool {
        matches!(self, Kind::Travel | Kind::Rapid)
    }
    /// Not a part of the printed object.
    pub(crate) fn is_helper(self) -> bool {
        matches!(self, Kind::Support | Kind::Interface | Kind::Skirt | Kind::Tower | Kind::Other)
    }
}

/// Moves that share one color, in the order of the file.
#[derive(Debug)]
pub struct Group {
    pub kind: Kind,
    /// Empty when the legend doesn't need it.
    pub name: &'static str,
    pub color: [u8; 3],
    /// Three per triangle into `positions`, or two per line into `lines`.
    pub indices: Vec<u32>,
    /// How many of `indices` are used up to each step.
    pub ends: Vec<u32>,
}

/// A tool path that is ready to draw.
#[derive(Default, Debug)]
pub struct Model {
    /// Relative to `center`.
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Travel moves, relative to `center`.
    pub lines: Vec<[f32; 3]>,
    pub groups: Vec<Group>,
    /// For each step of the slider, the height of its last move in millimeters.
    pub steps: Vec<f32>,
    /// The steps are layers; otherwise they are parts of the program.
    pub layers: bool,
    /// The number of layers in the file. 0: not a print, or unknown.
    pub layer_count: usize,
    pub print: bool,
    /// The middle of the box, in millimeters and in the coordinates of the file.
    pub center: [f64; 3],
    /// The box around what is printed or cut.
    pub size: [f64; 3],
    /// The part to show first. Purge lines and rapid moves may be outside.
    pub view_size: [f64; 3],
    /// The greatest distance from `center`.
    pub reach: f64,
    /// Not 0: moves are drawn with this radius, which has no meaning.
    pub tube: f32,
    /// "mm", "in", or empty when the file doesn't tell.
    pub unit: &'static str,
    /// Millimeters of filament.
    pub filament: Option<f64>,
    /// Seconds, as stated in the file.
    pub time: Option<f64>,
    /// What the picture doesn't show, for the user. Usually empty.
    pub notes: Vec<String>,
    /// Moves, and millimeters of cutting or printing, before any simplification.
    pub moves: u64,
    pub length: f64,
}

impl Model {
    pub fn triangle_count(&self) -> usize {
        self.groups.iter().filter(|g| !g.kind.is_travel()).map(|g| g.indices.len() / 3).sum()
    }
    pub fn note(&self) -> String {
        self.notes.join(" ")
    }
}

pub struct LoadOptions<'a> {
    pub cancelled: &'a dyn Fn() -> bool,
    /// More moves than this are simplified.
    pub max_segments: usize,
    /// How many points are kept while the file is read.
    pub max_points: usize,
    /// After this, only what was read is shown.
    pub max_time: Duration,
    /// Draws CNC paths thicker, for small pictures.
    pub thick: bool,
}
impl Default for LoadOptions<'_> {
    fn default() -> Self {
        LoadOptions {
            cancelled: &|| false,
            max_segments: 1_500_000,
            max_points: 12_000_000,
            max_time: Duration::from_secs(30),
            thick: false,
        }
    }
}
impl LoadOptions<'_> {
    /// For a small picture, soon.
    pub fn thumbnail() -> Self {
        LoadOptions { max_segments: 250_000, max_points: 3_000_000, max_time: Duration::from_secs(8), thick: true, ..Self::default() }
    }
    pub(crate) fn check(&self) -> Result<()> {
        if (self.cancelled)() {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
    pub(crate) fn deadline(&self) -> Instant {
        Instant::now() + self.max_time
    }
}
