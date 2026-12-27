//! The shape of an encoded update, of a state vector and of a cursor, walked before yrs
//! decodes them.
//!
//! yrs reserves room for a count the bytes declare before it reads that many entries, and
//! asserts on a few values it could refuse. The walk here reads the same fields in the same
//! order, allocates nothing, and refuses those bytes first.

use crate::bounded_reader::{BoundedReader, COUNT_TOO_LARGE, MALFORMED_INTEGER};
use tracing::instrument;

const UNKNOWN_VALUE: &str = "a value is not one the encoding has";
const CLIENT_TOO_LARGE: &str = "a client id is over 53 bits";
const CLOCK_OVERFLOWS: &str = "a clock runs past 32 bits";
const NESTED_TOO_DEEP: &str = "embedded values nest too deep";

/// How deep embedded values may nest: the limit `serde_json` puts on embedded JSON.
const DEPTH: u8 = 128;

type Checked<T = ()> = Result<T, &'static str>;

/// Refuses bytes yrs could not decode as an update in time and memory proportional to them.
#[instrument(level = "debug", skip_all, fields(bytes = bytes.len()))]
pub(crate) fn update(bytes: &[u8]) -> Checked {
    let mut reader = BoundedReader::new(bytes);
    // A writer's blocks: their count, the writer and the first clock.
    for _ in 0..reader.count(3)? {
        let blocks = reader.count(1)?;
        client(&mut reader)?;
        let mut clock = reader.var_u32()?;
        for _ in 0..blocks {
            clock = clock
                .checked_add(block(&mut reader)?)
                .ok_or(CLOCK_OVERFLOWS)?;
        }
    }
    // The delete set: for each writer, ranges of a clock and a length.
    for _ in 0..reader.count(2)? {
        client(&mut reader)?;
        for _ in 0..reader.count(2)? {
            let clock = reader.var_u32()?;
            clock
                .checked_add(reader.var_u32()?)
                .ok_or(CLOCK_OVERFLOWS)?;
        }
    }
    Ok(())
}

/// Refuses bytes yrs could not decode as a state vector in time and memory proportional to
/// them.
#[instrument(level = "debug", skip_all, fields(bytes = bytes.len()))]
pub(crate) fn state_vector(bytes: &[u8]) -> Checked {
    let mut reader = BoundedReader::new(bytes);
    for _ in 0..reader.count(2)? {
        id(&mut reader)?;
    }
    Ok(())
}

/// Refuses bytes yrs could not decode as a position in a text: what it is relative to (a
/// block, a named text or a nested one), then the side it sticks to, in one byte.
#[instrument(level = "debug", skip_all, fields(bytes = bytes.len()))]
pub(crate) fn cursor(bytes: &[u8]) -> Checked {
    let mut reader = BoundedReader::new(bytes);
    match reader.byte()? {
        0 | 2 => id(&mut reader)?,
        1 => drop(reader.string()?),
        _ => return Err(UNKNOWN_VALUE),
    }
    if reader.byte()? < 0x80 {
        Ok(())
    } else {
        Err(MALFORMED_INTEGER)
    }
}

fn client(reader: &mut BoundedReader<'_>) -> Checked {
    if reader.var_u64()? >> 53 == 0 {
        Ok(())
    } else {
        Err(CLIENT_TOO_LARGE)
    }
}

fn id(reader: &mut BoundedReader<'_>) -> Checked {
    client(reader)?;
    reader.var_u32().map(drop)
}

/// Reads one block and answers how many clock ticks it takes.
fn block(reader: &mut BoundedReader<'_>) -> Checked<u32> {
    let info = reader.byte()?;
    // A garbage-collected range (0) or a skipped one (10) is a length alone.
    if info == 0 || info == 10 {
        return reader.var_u32();
    }
    let (origin, right_origin) = (info & 0x80 != 0, info & 0x40 != 0);
    if origin {
        id(reader)?;
    }
    if right_origin {
        id(reader)?;
    }
    if !origin && !right_origin {
        // The parent: a named shared type or the id of a block.
        if reader.var_u32()? == 1 {
            reader.string()?;
        } else {
            id(reader)?;
        }
        if info & 0x20 != 0 {
            reader.string()?;
        }
    }
    content(reader, info & 0x0f)
}

fn content(reader: &mut BoundedReader<'_>, kind: u8) -> Checked<u32> {
    match kind {
        // Deleted content is its length.
        1 => reader.var_u32(),
        2 => json(reader),
        3 => reader.buf().map(|_| 1),
        4 => ticks(reader.string()?.encode_utf16().count()),
        5 => reader.string().map(|_| 1),
        6 => {
            reader.string()?;
            reader.string().map(|_| 1)
        }
        7 => shared_type(reader).map(|()| 1),
        8 => {
            let values = reader.count(1)?;
            for _ in 0..values {
                any(reader, 0)?;
            }
            ticks(values)
        }
        // A sub-document: its guid and its options.
        9 => {
            reader.string()?;
            any(reader, 0).map(|()| 1)
        }
        _ => Err(UNKNOWN_VALUE),
    }
}

// JSON strings: yrs reads one more than the count says.
fn json(reader: &mut BoundedReader<'_>) -> Checked<u32> {
    let strings = reader.count(1)? + 1;
    for _ in 0..strings {
        reader.string()?;
    }
    ticks(strings)
}

// A shared type; an XML element (3) carries its name.
fn shared_type(reader: &mut BoundedReader<'_>) -> Checked {
    match reader.byte()? {
        0..=2 | 4..=6 | 9 | 15 => Ok(()),
        3 => reader.string().map(drop),
        _ => Err(UNKNOWN_VALUE),
    }
}

fn ticks(len: usize) -> Checked<u32> {
    u32::try_from(len).map_err(|_| COUNT_TOO_LARGE)
}

/// Reads one embedded value.
fn any(reader: &mut BoundedReader<'_>, depth: u8) -> Checked {
    match reader.byte()? {
        120 | 121 | 126 | 127 => {}
        125 => signed(reader)?,
        124 => drop(reader.take(4)?),
        122 | 123 => drop(reader.take(8)?),
        119 => drop(reader.string()?),
        116 => drop(reader.buf()?),
        117 => {
            let depth = deeper(depth)?;
            for _ in 0..reader.wide_count(1)? {
                any(reader, depth)?;
            }
        }
        118 => {
            let depth = deeper(depth)?;
            for _ in 0..reader.wide_count(2)? {
                reader.string()?;
                any(reader, depth)?;
            }
        }
        _ => return Err(UNKNOWN_VALUE),
    }
    Ok(())
}

// yrs reads a nested value by calling itself, with no limit of its own.
fn deeper(depth: u8) -> Checked<u8> {
    if depth < DEPTH {
        Ok(depth + 1)
    } else {
        Err(NESTED_TOO_DEEP)
    }
}

// A signed integer: six bits, then seven a byte. The tenth byte holds bit 62 and up, and yrs
// overflows on anything past it.
fn signed(reader: &mut BoundedReader<'_>) -> Checked {
    let mut byte = reader.byte()?;
    for _ in 0..9 {
        if byte < 0x80 {
            return Ok(());
        }
        byte = reader.byte()?;
    }
    if byte > 1 {
        return Err(MALFORMED_INTEGER);
    }
    Ok(())
}
