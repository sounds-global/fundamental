//! [`BoundedReader`]: reads outside bytes without trusting a length they declare.

use std::ops::BitOr;
use std::str::from_utf8;

/// The bytes stop before what they announce.
pub(crate) const ENDS_EARLY: &str = "the bytes end early";
/// A variable-length integer runs on past any width.
pub(crate) const MALFORMED_INTEGER: &str = "a variable-length integer is malformed";
/// A count announces more entries than the bytes after it could hold.
pub(crate) const COUNT_TOO_LARGE: &str = "a count is larger than the bytes left";
/// A string is not UTF-8.
pub(crate) const NOT_UTF8: &str = "a string is not UTF-8";

/// A cursor over bytes in the Yjs (lib0) encoding. Every read is checked against the bytes
/// left, so reading costs time in proportion to their length and allocates nothing.
pub(crate) struct BoundedReader<'a> {
    left: &'a [u8],
}

impl<'a> BoundedReader<'a> {
    pub(crate) const fn new(bytes: &'a [u8]) -> Self {
        Self { left: bytes }
    }

    pub(crate) fn byte(&mut self) -> Result<u8, &'static str> {
        let (&byte, left) = self.left.split_first().ok_or(ENDS_EARLY)?;
        self.left = left;
        Ok(byte)
    }

    pub(crate) fn take(&mut self, len: usize) -> Result<&'a [u8], &'static str> {
        let (taken, left) = self.left.split_at_checked(len).ok_or(ENDS_EARLY)?;
        self.left = left;
        Ok(taken)
    }

    /// An unsigned integer of up to 64 bits.
    pub(crate) fn var_u64(&mut self) -> Result<u64, &'static str> {
        self.var(|bits, shift| u64::from(bits).wrapping_shl(shift))
    }

    /// An unsigned integer of up to 32 bits.
    pub(crate) fn var_u32(&mut self) -> Result<u32, &'static str> {
        self.var(|bits, shift| u32::from(bits).wrapping_shl(shift))
    }

    /// A count of entries of at least `entry` bytes each, refused when the bytes left cannot
    /// hold that many.
    pub(crate) fn count(&mut self, entry: usize) -> Result<usize, &'static str> {
        let count = self.var_u32()?;
        self.held(u64::from(count), entry)
    }

    /// [`count`](Self::count), for a count written with up to 64 bits.
    pub(crate) fn wide_count(&mut self, entry: usize) -> Result<usize, &'static str> {
        let count = self.var_u64()?;
        self.held(count, entry)
    }

    /// Bytes with their length in front.
    pub(crate) fn buf(&mut self) -> Result<&'a [u8], &'static str> {
        let len = self.count(1)?;
        self.take(len)
    }

    /// A UTF-8 string with its length in bytes in front.
    pub(crate) fn string(&mut self) -> Result<&'a str, &'static str> {
        from_utf8(self.buf()?).map_err(|_| NOT_UTF8)
    }

    fn held(&self, count: u64, entry: usize) -> Result<usize, &'static str> {
        usize::try_from(count)
            .ok()
            .filter(|count| {
                count
                    .checked_mul(entry)
                    .is_some_and(|bytes| bytes <= self.left.len())
            })
            .ok_or(COUNT_TOO_LARGE)
    }

    // Reads what yrs reads from the same bytes: seven bits a byte, lowest first, a shift past
    // the width wrapping around, and at most eleven bytes.
    fn var<T>(&mut self, shifted: impl Fn(u8, u32) -> T) -> Result<T, &'static str>
    where
        T: Default + BitOr<Output = T>,
    {
        let mut number = T::default();
        for shift in (0..=70).step_by(7) {
            let byte = self.byte()?;
            number = number | shifted(byte & 0x7f, shift);
            if byte < 0x80 {
                return Ok(number);
            }
        }
        Err(MALFORMED_INTEGER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integers_strings_and_bytes_are_read_in_order() {
        let mut reader = BoundedReader::new(&[0x2a, 0xac, 0x02, 2, b'h', b'i', 1, 9, 7]);

        assert_eq!(reader.var_u32(), Ok(42));
        assert_eq!(reader.var_u64(), Ok(300));
        assert_eq!(reader.string(), Ok("hi"));
        assert_eq!(reader.buf(), Ok(&[9][..]));
        assert_eq!(reader.byte(), Ok(7));
    }

    #[test]
    fn a_count_is_held_only_when_the_bytes_left_can_hold_its_entries() {
        assert_eq!(BoundedReader::new(&[2, 0, 0, 0, 0]).count(2), Ok(2));
        assert_eq!(BoundedReader::new(&[0]).count(2), Ok(0));
        assert_eq!(
            BoundedReader::new(&[3, 0, 0, 0, 0]).count(2),
            Err(COUNT_TOO_LARGE)
        );
        let huge = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01];
        assert_eq!(
            BoundedReader::new(&huge).wide_count(1),
            Err(COUNT_TOO_LARGE)
        );
        assert_eq!(BoundedReader::new(&[5, b'a']).buf(), Err(COUNT_TOO_LARGE));
    }

    #[test]
    fn a_read_past_the_end_is_refused() {
        assert_eq!(BoundedReader::new(&[]).byte(), Err(ENDS_EARLY));
        assert_eq!(BoundedReader::new(&[0x80]).var_u32(), Err(ENDS_EARLY));
        assert_eq!(BoundedReader::new(&[1, 2]).take(3), Err(ENDS_EARLY));
    }

    #[test]
    fn an_integer_that_runs_on_is_refused() {
        assert_eq!(
            BoundedReader::new(&[0xff; 12]).var_u64(),
            Err(MALFORMED_INTEGER)
        );
    }

    #[test]
    fn a_string_that_is_not_utf8_is_refused() {
        assert_eq!(BoundedReader::new(&[1, 0xff]).string(), Err(NOT_UTF8));
    }
}
