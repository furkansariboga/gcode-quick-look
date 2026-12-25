//! Splits a line of G-code into words. Numbers never depend on the locale.

/// Values larger than this (in millimeters or inches) are not believed.
pub const MAX_VALUE: f64 = 1e6;

pub const fn bit(letter: u8) -> u32 {
    1 << (letter - b'A')
}

/// The words of one line.
#[derive(Default)]
pub struct Words {
    /// Which letters have a value.
    pub has: u32,
    /// Which letters have something that can't be read, such as a variable.
    pub bad: u32,
    values: [f64; 26],
    /// G codes times 10.
    pub g: [u16; 12],
    pub g_count: usize,
    pub m: [u16; 6],
    pub m_count: usize,
    /// Sets or uses a variable.
    pub variable: bool,
    /// Has something that isn't a G-code word.
    pub invalid: bool,
}

/// What a line is, apart from its words.
#[derive(PartialEq, Debug)]
pub enum Line<'a> {
    Words,
    Empty,
    /// A command with a name, such as START_PRINT or CYCLE81(...).
    Named(&'a [u8]),
    /// The text after the O and its number or name.
    Program(&'a [u8]),
}

/// Reads an unsigned decimal number. Returns the value and what is after it.
fn digits(s: &[u8]) -> Option<(f64, &[u8])> {
    let (mut mantissa, mut scale, mut i, mut any) = (0u64, 0i32, 0, false);
    let mut fraction = false;
    while i < s.len() {
        match s[i] {
            c @ b'0'..=b'9' => {
                any = true;
                if mantissa < 10_000_000_000_000_000 {
                    mantissa = mantissa * 10 + u64::from(c - b'0');
                    scale -= i32::from(fraction);
                } else if !fraction {
                    scale = scale.saturating_add(1);
                }
            }
            b'.' if !fraction => fraction = true,
            _ => break,
        }
        i += 1;
    }
    const POWERS: [f64; 19] =
        [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18];
    let value = if scale <= 0 {
        mantissa as f64 / POWERS[(-scale).min(18) as usize]
    } else {
        mantissa as f64 * 10f64.powi(scale)
    };
    any.then_some((value, &s[i..]))
}

fn blank(s: &[u8]) -> &[u8] {
    let n = s.iter().position(|c| !matches!(c, b' ' | b'\t')).unwrap_or(s.len());
    &s[n..]
}

/// Where a comment in brackets ends. Brackets in it count when all are closed;
/// otherwise the first one ends the comment. Doesn't look far, because a line
/// can be a megabyte with a comment at every place.
fn comment_end(s: &[u8]) -> usize {
    let (mut depth, mut first) = (0usize, None);
    for (i, &c) in s.iter().enumerate().take(1000) {
        match c {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
                first = first.or(Some(i));
            }
            _ => {}
        }
    }
    first.or_else(|| s.iter().position(|&c| c == b')')).unwrap_or(s.len())
}

/// Skips an expression: a variable, brackets, or a function of them.
fn expression(mut s: &[u8]) -> &[u8] {
    let mut depth = 0usize;
    while let Some(&c) = s.first() {
        match c {
            b'[' | b'(' => depth += 1,
            b']' | b')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &s[1..];
                }
            }
            _ if depth > 0 => {}
            b'#' | b'<' | b'>' | b'_' | b'.' | b'0'..=b'9' | b'-' | b'+' | b'=' | b'$' | b'*' | b'/' => {}
            _ => return s,
        }
        s = &s[1..];
    }
    s
}

impl Words {
    pub fn get(&self, letter: u8) -> Option<f64> {
        (self.has & bit(letter) != 0).then(|| self.values[(letter - b'A') as usize])
    }
    pub fn g_codes(&self) -> &[u16] {
        &self.g[..self.g_count]
    }
    pub fn m_codes(&self) -> &[u16] {
        &self.m[..self.m_count]
    }

    /// Reads a line. Calls `comment` with the text of each comment.
    pub fn read<'a>(&mut self, line: &'a [u8], comment: &mut dyn FnMut(&'a [u8], bool)) -> Line<'a> {
        (self.has, self.bad, self.g_count, self.m_count) = (0, 0, 0, 0);
        (self.variable, self.invalid) = (false, false);
        let mut s = line;
        let mut empty = true;
        loop {
            s = blank(s);
            let Some(&c) = s.first() else { break };
            let letter = c.to_ascii_uppercase();
            match letter {
                b';' => {
                    comment(&s[1..], true);
                    break;
                }
                b'(' => {
                    let end = comment_end(s);
                    comment(&s[1..end], false);
                    s = &s[(end + 1).min(s.len())..];
                }
                // A program mark, a checksum, a setting, or a program number.
                b'%' | b'*' | b'$' | b':' => break,
                b'/' if empty => s = &s[1..],
                b'#' => {
                    self.variable = true;
                    return Line::Words;
                }
                b'O' if self.has & !bit(b'N') == 0 && self.g_count + self.m_count == 0 => {
                    let rest = blank(&s[1..]);
                    let n = match rest.first() {
                        Some(b'<') => rest.iter().position(|&c| c == b'>').map_or(rest.len(), |n| n + 1),
                        _ => rest.iter().position(|c| !c.is_ascii_digit()).unwrap_or(rest.len()),
                    };
                    if n == 0 {
                        return Line::Named(s);
                    }
                    return Line::Program(blank(&rest[n..]));
                }
                b'A'..=b'Z' => {
                    let mut rest = blank(&s[1..]);
                    let mut assigned = false;
                    if rest.first() == Some(&b'=') {
                        rest = blank(&rest[1..]);
                        assigned = true;
                    }
                    let mut target = letter;
                    if letter == b'C' && rest.len() > 2 && rest[0].eq_ignore_ascii_case(&b'R') && rest[1] == b'=' {
                        target = b'R'; // the arc radius on Siemens controls
                        rest = blank(&rest[2..]);
                    } else if !assigned && s.len() > 1 && (s[1].is_ascii_alphabetic() || s[1] == b'_') {
                        return Line::Named(s);
                    }
                    let mut negative = false;
                    let signed = matches!(rest.first(), Some(b'-' | b'+'));
                    if signed {
                        negative = rest[0] == b'-';
                        rest = blank(&rest[1..]);
                    }
                    let mask = bit(target);
                    match rest.first() {
                        Some(b'"') => {
                            let end = rest[1..].iter().position(|&c| c == b'"').map_or(rest.len(), |n| n + 2);
                            s = &rest[end..];
                        }
                        Some(b'#' | b'[' | b'{' | b'<') => {
                            self.variable = true;
                            self.bad |= mask;
                            s = expression(rest);
                            if s.len() == rest.len() {
                                s = &rest[1..];
                            }
                        }
                        _ => match digits(rest) {
                            Some((v, after)) => {
                                s = after;
                                let v = if negative { -v } else { v };
                                match target {
                                    b'G' | b'M' => {
                                        let code = if (0.0..6000.0).contains(&v) { (v * 10.0).round() as u16 } else { u16::MAX };
                                        let (list, n): (&mut [u16], _) =
                                            if target == b'G' { (&mut self.g, &mut self.g_count) } else { (&mut self.m, &mut self.m_count) };
                                        if *n < list.len() {
                                            list[*n] = code;
                                            *n += 1;
                                        }
                                    }
                                    _ if v.abs() <= MAX_VALUE || matches!(target, b'F' | b'S' | b'N' | b'E' | b'T' | b'P') => {
                                        self.values[(target - b'A') as usize] = v;
                                        self.has |= mask;
                                        self.bad &= !mask;
                                    }
                                    _ => self.bad |= mask,
                                }
                                // Something like X=AC(5), or a second sign.
                                if s.first() == Some(&b'(') && assigned {
                                    self.bad |= mask;
                                    s = expression(s);
                                }
                            }
                            // A letter alone, as in "G28 X" or "M84 X Y".
                            None if !signed && !assigned => {
                                self.bad |= mask;
                                s = &s[1..];
                            }
                            None => {
                                self.bad |= mask;
                                let n = rest.iter().position(|c| matches!(c, b' ' | b'\t' | b';')).unwrap_or(rest.len());
                                s = &rest[n..];
                                self.invalid = true;
                            }
                        },
                    }
                }
                _ => {
                    self.invalid = true;
                    s = &s[1..];
                }
            }
            empty = false;
        }
        if empty {
            Line::Empty
        } else {
            Line::Words
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Words {
        let mut w = Words::default();
        w.read(line.as_bytes(), &mut |_, _| ());
        w
    }

    #[test]
    fn numbers() {
        let w = read("n10g1x-1.25Y+.5 Z 3. F1200 (X9) E0.00001;Z8");
        assert_eq!(w.g_codes(), [10]);
        assert_eq!(w.get(b'X'), Some(-1.25));
        assert_eq!(w.get(b'Y'), Some(0.5));
        assert_eq!(w.get(b'Z'), Some(3.0));
        assert_eq!(w.get(b'E'), Some(0.00001));
        assert_eq!(read("G90.1").g_codes(), [901]);
        assert_eq!(read("X123456.7890123456789").get(b'X'), Some(123_456.789_012_345_67));
        let huge = read(&format!("X{}", "9".repeat(400)));
        assert!(huge.get(b'X').is_none() && huge.bad == bit(b'X'));
        for bad in ["XNAN", "Xinf", "X--5", "X[#1+2]", "X#5", "X-#5", "X1E3"] {
            let w = read(bad);
            assert!(w.get(b'X').is_none_or(|v| v == 1.0), "{bad}");
        }
    }

    #[test]
    fn kinds_of_lines() {
        let mut w = Words::default();
        let mut line = |s: &'static str| w.read(s.as_bytes(), &mut |_, _| ());
        assert_eq!(line("  "), Line::Empty);
        assert_eq!(line("O1000 (NAME)"), Line::Program(b"(NAME)"));
        assert_eq!(line("o<probe> call [1]"), Line::Program(b"call [1]"));
        assert_eq!(line("N5 CYCLE81(5,0)"), Line::Named(b"CYCLE81(5,0)"));
        assert_eq!(line("X10CR=5"), Line::Words);
        assert_eq!(read("G2 X10 CR=5").get(b'R'), Some(5.0));
        assert_eq!(read("G1 X=10.5").get(b'X'), Some(10.5));
    }
}
