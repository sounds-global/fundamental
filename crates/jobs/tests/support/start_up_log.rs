//! What a surface logs at start about pending jobs, and the check that counts it.

/// What a surface logs at start when it finds pending jobs of a kind it does not serve.
pub const UNSERVED: &str = "pending jobs are stored under kinds this surface does not serve";

/// What a surface logs at start when it could not count the pending jobs.
pub const UNCOUNTED: &str = "pending jobs could not be counted by kind";

/// Exactly `expected` logged lines are the start-up error for pending jobs nothing serves.
pub fn unserved_errors(expected: usize) -> impl Fn(&[&str]) -> Result<(), String> {
    move |lines| {
        let found = lines
            .iter()
            .filter(|line| line.contains("ERROR") && line.contains(UNSERVED))
            .count();
        if found == expected {
            Ok(())
        } else {
            Err(format!("{found} start-up errors, not {expected}"))
        }
    }
}
