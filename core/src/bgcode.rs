//! Binary G-code (.bgcode), as specified by the libbgcode project. Gives the
//! metadata as comments, followed by the G-code.

use std::io::{Error, ErrorKind, Read, Result};

const MAX_BLOCK: usize = 64 << 20;
/// Pictures and empty blocks in a row. A real file has only a few.
const MAX_SILENT: usize = 1000;

pub struct Reader<R> {
    input: R,
    started: bool,
    checksum: bool,
    text: Vec<u8>,
    at: usize,
    meatpack: MeatPack,
}

fn damaged() -> Error {
    Error::new(ErrorKind::InvalidData, "The binary G-code file is damaged.")
}

impl<R: Read> Reader<R> {
    pub fn new(input: R) -> Self {
        Reader { input, started: false, checksum: false, text: Vec::new(), at: 0, meatpack: MeatPack::default() }
    }

    fn numbers<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut b = [0; N];
        self.input.read_exact(&mut b).map_err(|_| damaged())?;
        Ok(b)
    }
    fn u16(&mut self) -> Result<u16> {
        self.numbers().map(u16::from_le_bytes)
    }
    fn u32(&mut self) -> Result<u32> {
        self.numbers().map(u32::from_le_bytes)
    }

    /// Reads the next block into `text`. Returns `false` at the end.
    fn block(&mut self) -> Result<bool> {
        if !self.started {
            self.started = true;
            let _magic = self.u32()?;
            let version = self.u32()?;
            let checksum = self.u16()?;
            if version != 1 || checksum > 1 {
                return Err(Error::new(ErrorKind::InvalidData, "This version of binary G-code is not supported."));
            }
            self.checksum = checksum == 1;
        }
        let mut first = [0; 2];
        if self.input.read(&mut first[..1])? == 0 {
            return Ok(false);
        }
        self.input.read_exact(&mut first[1..]).map_err(|_| damaged())?;
        let kind = u16::from_le_bytes(first);
        let compression = self.u16()?;
        let size = self.u32()? as usize;
        let stored = if compression == 0 { size } else { self.u32()? as usize };
        if size > MAX_BLOCK || stored > MAX_BLOCK || kind > 5 {
            return Err(damaged());
        }
        let encoding = self.u16()?;
        if kind == 5 {
            self.u32()?; // the size of a picture
        }
        // Grows with what is really there, not with what the header says.
        let mut data = Vec::new();
        (&mut self.input).take(stored as u64).read_to_end(&mut data)?;
        if data.len() != stored {
            return Err(damaged());
        }
        if self.checksum {
            self.u32()?;
        }
        self.text.clear();
        self.at = 0;
        if kind == 5 {
            return Ok(true);
        }
        let data = match compression {
            0 => data,
            1 => miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&data, size).map_err(|_| damaged())?,
            2 => heatshrink(&data, 11, 4, size),
            3 => heatshrink(&data, 12, 4, size),
            _ => return Err(damaged()),
        };
        if data.len() != size {
            return Err(damaged());
        }
        match (kind, encoding) {
            (1, 0) => self.text = data,
            (1, 1 | 2) => self.meatpack.decode(&data, &mut self.text),
            (1, _) => return Err(damaged()),
            _ => {
                for line in data.split(|&c| c == b'\n') {
                    self.text.push(b';');
                    // "name=value" becomes "name = value", as in text files.
                    match line.iter().position(|&c| c == b'=') {
                        Some(n) => {
                            self.text.extend(&line[..n]);
                            self.text.extend(b" = ");
                            self.text.extend(&line[n + 1..]);
                        }
                        None => self.text.extend(line),
                    }
                    self.text.push(b'\n');
                }
            }
        }
        Ok(true)
    }
}

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, out: &mut [u8]) -> Result<usize> {
        let mut silent = 0;
        while self.at == self.text.len() {
            if !self.block()? {
                return Ok(0);
            }
            silent += 1;
            if silent > MAX_SILENT {
                return Err(damaged());
            }
        }
        let n = out.len().min(self.text.len() - self.at);
        out[..n].copy_from_slice(&self.text[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// Stops at `size` bytes, or where the data makes no sense.
fn heatshrink(data: &[u8], window: u32, lookahead: u32, size: usize) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let (mut at, end) = (0usize, data.len() * 8);
    let mut bits = |n: u32| {
        if at + n as usize > end {
            return None;
        }
        let mut v = 0usize;
        for _ in 0..n {
            v = v << 1 | usize::from(data[at / 8] >> (7 - at % 8) & 1);
            at += 1;
        }
        Some(v)
    };
    while out.len() < size {
        let Some(literal) = bits(1) else { break };
        if literal == 1 {
            let Some(b) = bits(8) else { break };
            out.push(b as u8);
        } else {
            let (Some(back), Some(count)) = (bits(window), bits(lookahead)) else { break };
            for _ in 0..(count + 1).min(size - out.len()) {
                // Before the start, the window holds zeros.
                out.push(out.len().checked_sub(back + 1).map_or(0, |i| out[i]));
            }
        }
    }
    out
}

/// Two characters per byte. The state goes on from one block to the next.
#[derive(Default)]
struct MeatPack {
    packing: bool,
    no_spaces: bool,
    signals: u8,
    /// Full characters that still follow, and what comes after the first.
    waiting: u8,
    held: Option<u8>,
}

impl MeatPack {
    fn character(&self, n: u8) -> u8 {
        match n {
            0..=9 => b'0' + n,
            10 => b'.',
            11 => b" E"[usize::from(self.no_spaces)],
            12 => b'\n',
            13 => b'G',
            _ => b'X',
        }
    }

    fn decode(&mut self, data: &[u8], out: &mut Vec<u8>) {
        for &b in data {
            if b == 0xff {
                if self.signals == 1 {
                    self.signals = 2;
                    continue;
                }
                if self.signals == 0 {
                    self.signals = 1;
                    continue;
                }
            }
            if self.signals == 2 {
                self.signals = 0;
                match b {
                    251 => self.packing = true,
                    250 => self.packing = false,
                    249 => (self.packing, self.no_spaces) = (false, false),
                    247 => self.no_spaces = true,
                    246 => self.no_spaces = false,
                    _ => {}
                }
                continue;
            }
            if self.signals == 1 {
                self.signals = 0;
                self.byte(0xff, out);
            }
            self.byte(b, out);
        }
    }

    fn byte(&mut self, b: u8, out: &mut Vec<u8>) {
        if !self.packing {
            out.push(b);
        } else if self.waiting > 0 {
            out.push(b);
            self.waiting -= 1;
            if let Some(c) = self.held.take() {
                out.push(c);
            }
        } else {
            let (low, high) = (b & 15, b >> 4);
            match (low, high) {
                (15, 15) => self.waiting = 2,
                (15, _) => (self.waiting, self.held) = (1, Some(self.character(high))),
                (_, 15) => {
                    out.push(self.character(low));
                    if low != 12 {
                        self.waiting = 1;
                    }
                }
                _ => {
                    out.push(self.character(low));
                    if low != 12 {
                        out.push(self.character(high));
                    }
                }
            }
        }
    }
}
