//! [`variable_hash`]: a variable's name as a number a type can carry.

/// The 64-bit FNV-1a hash of `name`, a variable's name without its `$`.
///
/// A constant generic cannot be a string, so [`Selects`](crate::Selects) names a variable by
/// this number. `typeql!` and `#[derive(TypeqlRow)]` both write it as a call to this function,
/// so the two always agree.
///
/// ```
/// use fundamental_typeql::variable_hash;
///
/// const NAME: u64 = variable_hash("name");
/// assert_eq!(NAME, variable_hash("name"));
/// assert_ne!(NAME, variable_hash("names"));
/// ```
#[must_use]
pub const fn variable_hash(name: &str) -> u64 {
    let bytes = name.as_bytes();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut index = 0;
    while index < bytes.len() {
        // Lossless: a `u8` widened.
        hash ^= bytes[index] as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        index += 1;
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_fnv_1a() {
        assert_eq!(variable_hash(""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(variable_hash("a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn two_names_have_two_hashes() {
        assert_ne!(variable_hash("p"), variable_hash("q"));
        assert_ne!(variable_hash("ab"), variable_hash("ba"));
    }
}
