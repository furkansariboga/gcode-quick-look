//! Gives the lines of a file, without reading all of it into memory.

use crate::bgcode;
use crate::model::{Error, LoadOptions, Result};
use std::io::{Read, Seek, SeekFrom};

const CHUNK: usize = 1 << 20;

pub fn failed(e: std::io::Error) -> Error {
    if e.kind() == std::io::ErrorKind::InvalidData {
        return Error::Message(e.to_string().into());
    }
    Error::Message(format!("The file can't be read: {e}").into())
}

/// Opens the text from its start. Unpacks binary G-code.
pub fn open<'a, R: Read + Seek + 'a>(file: &'a mut R) -> Result<Box<dyn Read + 'a>> {
    file.seek(SeekFrom::Start(0)).map_err(failed)?;
    let mut magic = [0; 4];
    let mut n = 0;
    while n < 4 {
        match file.read(&mut magic[n..]).map_err(failed)? {
            0 => break,
            k => n += k,
        }
    }
    file.seek(SeekFrom::Start(0)).map_err(failed)?;
    Ok(match &magic {
        b"GCDE" => Box::new(bgcode::Reader::new(file)),
        _ => Box::new(file),
    })
}

/// Calls `line` for each line, until it returns `false`. Lines without an end
/// are cut into parts of a megabyte.
pub fn lines(mut input: impl Read, options: &LoadOptions, mut line: impl FnMut(&[u8]) -> Result<bool>) -> Result<()> {
    let mut buffer = vec![0; CHUNK];
    let mut used = 0;
    loop {
        options.check()?;
        let n = input.read(&mut buffer[used..]).map_err(failed)?;
        let end = used + n;
        let mut from = 0;
        while let Some(length) = find_end(&buffer[from..end]) {
            if !line(&buffer[from..from + length])? {
                return Ok(());
            }
            from += length + 1;
        }
        if n == 0 || (from == 0 && end == buffer.len()) {
            if from < end && !line(&buffer[from..end])? {
                return Ok(());
            }
            if n == 0 {
                return Ok(());
            }
            from = end;
        }
        buffer.copy_within(from..end, 0);
        used = end - from;
    }
}

fn find_end(s: &[u8]) -> Option<usize> {
    // Eight bytes at a time.
    const ONES: u64 = 0x0101_0101_0101_0101;
    let mut i = 0;
    while let Some(part) = s.get(i..i + 8) {
        let v = u64::from_le_bytes(part.try_into().unwrap_or_default());
        let zero = |x: u64| x.wrapping_sub(ONES) & !x & (ONES << 7);
        let hit = zero(v ^ (ONES * 10)) | zero(v ^ (ONES * 13));
        if hit != 0 {
            return Some(i + hit.trailing_zeros() as usize / 8);
        }
        i += 8;
    }
    s[i..].iter().position(|&c| c == b'\n' || c == b'\r').map(|n| i + n)
}
