//! [`targets`]: the targets of a `fun dev` command line, for a unit test to resolve.

/// `names` as the owned targets `fun dev` takes.
pub(crate) fn targets(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}
