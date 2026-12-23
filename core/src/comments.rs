//! What slicers write in comments: features, layers, line sizes, and facts
//! about the print.

use crate::model::Kind;

#[derive(Default)]
pub struct Comments {
    /// Of the moves that follow.
    pub feature: Option<Kind>,
    /// Millimeters.
    pub width: Option<f64>,
    pub height: Option<f64>,
    /// Goes up at each layer.
    pub layer: u32,
    layer_style: Option<LayerStyle>,
    simplify3d: bool,
    pub time: Option<f64>,
    /// How good the source of `time` is.
    time_rank: u8,
    pub filament: Option<f64>,
}

#[derive(Clone, Copy, PartialEq)]
enum LayerStyle {
    Change,
    Number,
    Word,
}

fn after<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let head = text.get(..start.len())?;
    head.eq_ignore_ascii_case(start).then(|| text[start.len()..].trim_start())
}

/// The number at the start.
fn number(text: &str) -> Option<f64> {
    let text = text.trim_start();
    let n = text.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(text.len());
    text[..n].parse().ok().filter(|v: &f64| v.is_finite())
}

/// Adds up "1.5, 2.5" or "1.2m, 0.3m".
fn sum(text: &str) -> Option<f64> {
    let values = text.split([',', ';']).map_while(number);
    let (total, n) = values.fold((0.0, 0), |(t, n), v| (t + v, n + 1));
    (n > 0).then_some(total)
}

/// "1d 2h 3m 4s", "1 hours 2 minutes", "01:02:03" or a number of seconds.
fn seconds(text: &str) -> Option<f64> {
    let text = text.trim();
    if text.contains(':') {
        let mut total = 0.0;
        for part in text.split_whitespace().next()?.split(':') {
            total = total * 60.0 + part.parse::<u32>().ok().map(f64::from)?;
        }
        return Some(total);
    }
    let (mut total, mut rest, mut any) = (0.0, text, false);
    while let Some(v) = number(rest) {
        rest = rest.trim_start().trim_start_matches(|c: char| c.is_ascii_digit() || c == '.').trim_start();
        total += v * match rest.bytes().next().map(|b| b.to_ascii_lowercase()) {
            Some(b'd') => 86400.0,
            Some(b'h') => 3600.0,
            Some(b'm') => 60.0,
            Some(b's') | None => 1.0,
            _ => break,
        };
        any = true;
        rest = rest.trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == ',');
    }
    any.then_some(total)
}

/// Names from PrusaSlicer, SuperSlicer, OrcaSlicer, Bambu Studio, Cura,
/// Simplify3D and others.
pub fn feature(name: &str) -> Option<Kind> {
    let name = name.trim().to_ascii_lowercase().replace(['-', '_'], " ");
    let has = |s: &str| name.contains(s);
    Some(if name.is_empty() {
        return None;
    } else if has("interface") || has("support transition") || has("dense support") {
        Kind::Interface
    } else if has("support") {
        Kind::Support
    } else if has("skirt") || has("brim") || has("raft") {
        Kind::Skirt
    } else if has("prime") || has("wipe tower") || has("ooze shield") {
        Kind::Tower
    } else if has("bridge") {
        Kind::Bridge
    } else if has("overhang") {
        Kind::Overhang
    } else if has("ironing") {
        Kind::Ironing
    } else if has("gap") || has("thin wall") {
        Kind::GapFill
    } else if has("wall inner") || has("inner wall") || has("internal perimeter") || has("inner perimeter") || has("internal single") {
        Kind::InnerWall
    } else if has("outer") || has("external") {
        Kind::OuterWall
    } else if has("perimeter") || has("wall") {
        Kind::InnerWall
    } else if has("bottom") {
        Kind::BottomSurface
    } else if has("top") || name == "skin" {
        Kind::TopSurface
    } else if has("solid") {
        Kind::SolidInfill
    } else if has("fill") {
        Kind::Infill
    } else {
        Kind::Other
    })
}

impl Comments {
    fn next_layer(&mut self, style: LayerStyle) {
        // Some slicers write two marks for each layer. The first kind counts.
        if *self.layer_style.get_or_insert(style) == style {
            self.layer = self.layer.saturating_add(1);
        }
    }
    fn set_time(&mut self, text: &str, rank: u8) {
        if rank > self.time_rank {
            if let Some(t) = seconds(text).filter(|&t| t > 0.0) {
                (self.time, self.time_rank) = (Some(t), rank);
            }
        }
    }
    fn set_size(size: &mut Option<f64>, text: &str) {
        if let Some(v) = number(text) {
            *size = (v > 0.01 && v < 20.0).then_some(v);
        }
    }

    /// `text` is what follows the semicolon.
    pub fn read(&mut self, text: &[u8]) {
        let start = text.iter().position(|&c| c != b' ' && c != b'\t' && c != b';').unwrap_or(text.len());
        let text = &text[start..];
        // Most comments are embedded pictures and settings. Only look closer at a few.
        let Some(first) = text.first() else { return };
        if text.len() > 300 {
            return;
        }
        let first = first.to_ascii_lowercase();
        if !self.simplify3d && !b"tfzhwlcemsbpgv".contains(&first) {
            return;
        }
        let Ok(text) = std::str::from_utf8(text) else { return };
        let text = text.trim_end();
        match first {
            b't' => {
                if let Some(t) = after(text, "TYPE:") {
                    self.feature = feature(t);
                } else if let Some(t) = after(text, "TIME:") {
                    self.set_time(t, 2);
                } else if let Some(t) = after(text, "total filament length [mm] :") {
                    self.filament = sum(t).or(self.filament);
                } else if let Some(t) = after(text, "tool H") {
                    Self::set_size(&mut self.height, t);
                    if let Some((_, w)) = t.split_once('W') {
                        Self::set_size(&mut self.width, w);
                    }
                }
            }
            b'f' => {
                if let Some(t) = after(text, "FEATURE:").or_else(|| after(text, "feature ")) {
                    self.feature = feature(t);
                } else if let Some(t) = after(text, "filament used [mm] =") {
                    self.filament = sum(t).or(self.filament);
                } else if let Some(t) = after(text, "Filament used:") {
                    self.filament = sum(t).map(|m| m * 1000.0).filter(|&v| v > 0.0).or(self.filament);
                } else if let Some(t) = after(text, "Filament length:") {
                    self.filament = number(t).or(self.filament);
                }
            }
            b'h' => {
                if let Some(t) = after(text, "HEIGHT:") {
                    Self::set_size(&mut self.height, t);
                }
            }
            b'w' => {
                if let Some(t) = after(text, "WIDTH:") {
                    Self::set_size(&mut self.width, t);
                }
            }
            b'l' => {
                if text.eq_ignore_ascii_case("LAYER_CHANGE") {
                    self.next_layer(LayerStyle::Change);
                } else if let Some(t) = after(text, "LAYER:") {
                    if t.starts_with(|c: char| c == '-' || c.is_ascii_digit()) {
                        self.next_layer(LayerStyle::Number);
                    }
                } else if let Some(t) = after(text, "LAYER_HEIGHT:").or_else(|| after(text, "Layer height:")) {
                    Self::set_size(&mut self.height, t);
                } else if let Some(t) = after(text, "LINE_WIDTH:") {
                    Self::set_size(&mut self.width, t);
                } else if self.simplify3d && after(text, "layer ").is_some_and(|t| t.contains("Z =")) {
                    self.next_layer(LayerStyle::Word);
                }
            }
            b'c' if text.eq_ignore_ascii_case("CHANGE_LAYER") => self.next_layer(LayerStyle::Change),
            b'e' => {
                if let Some(t) = after(text, "estimated printing time (normal mode) =") {
                    self.set_time(t, 4);
                }
            }
            b'm' => {
                if let Some(t) = after(text, "model printing time:") {
                    let total = t.split_once("total estimated time:").map_or(t.split(';').next().unwrap_or(t), |x| x.1);
                    self.set_time(total, 4);
                }
            }
            b'b' => {
                if let Some(t) = after(text, "Build time:") {
                    self.set_time(t, 3);
                }
            }
            b'p' => {
                if let Some(t) = after(text, "Print time:") {
                    self.set_time(t, 1);
                }
            }
            b'g' if after(text, "G-Code generated by Simplify3D").is_some() => self.simplify3d = true,
            _ => {}
        }
        // Simplify3D 4 writes the bare name.
        if self.simplify3d && text.len() < 40 && !text.contains([':', ',', '=']) {
            const NAMES: [&str; 14] = [
                "outer perimeter", "inner perimeter", "external single extrusion", "internal single extrusion", "infill",
                "solid layer", "bridge", "gap fill", "skirt", "raft", "support", "dense support", "prime pillar", "ooze shield",
            ];
            if NAMES.iter().any(|n| n.eq_ignore_ascii_case(text)) {
                self.feature = feature(text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(seconds("1d 2h 3m 4s"), Some(93784.0));
        assert_eq!(seconds("0 hours 28 minutes"), Some(1680.0));
        assert_eq!(seconds("01:02:03"), Some(3723.0));
        assert_eq!(seconds("5025"), Some(5025.0));
        assert_eq!(seconds("soon"), None);
    }

    #[test]
    fn features() {
        for (name, kind) in [
            ("External perimeter", Kind::OuterWall), ("Outer wall", Kind::OuterWall), ("WALL-OUTER", Kind::OuterWall),
            ("Perimeter", Kind::InnerWall), ("Inner wall", Kind::InnerWall), ("WALL-INNER", Kind::InnerWall),
            ("Overhang perimeter", Kind::Overhang), ("Top solid infill", Kind::TopSurface), ("SKIN", Kind::TopSurface),
            ("Bottom surface", Kind::BottomSurface), ("Internal solid infill", Kind::SolidInfill), ("Sparse infill", Kind::Infill),
            ("Internal infill", Kind::Infill), ("FILL", Kind::Infill), ("Bridge infill", Kind::Bridge), ("Gap infill", Kind::GapFill),
            ("Support material interface", Kind::Interface), ("SUPPORT-INTERFACE", Kind::Interface), ("SUPPORT", Kind::Support),
            ("Skirt/Brim", Kind::Skirt), ("PRIME-TOWER", Kind::Tower), ("Wipe tower", Kind::Tower), ("Custom", Kind::Other),
        ] {
            assert_eq!(feature(name), Some(kind), "{name}");
        }
    }

    #[test]
    fn facts() {
        let mut c = Comments::default();
        for line in [" model printing time: 22m 2s; total estimated time: 28m 36s", " total filament length [mm] : 100.5,20", "TIME:7"] {
            c.read(line.as_bytes());
        }
        assert_eq!((c.time, c.filament), (Some(1716.0), Some(120.5)));
        for line in ["LAYER_CHANGE", "LAYER:1", "LAYER_CHANGE", "LAYER:2", "LAYER_COUNT:9"] {
            c.read(line.as_bytes());
        }
        assert_eq!(c.layer, 2);
        let mut c = Comments::default();
        c.read(b"Filament used: 1.5m, 0.25m");
        assert_eq!(c.filament, Some(1750.0));
    }
}
