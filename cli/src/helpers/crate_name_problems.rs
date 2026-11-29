//! [`crate_name_problems`]: the rules a project, app or domain name follows to name a crate.

/// The names a crate cannot take: the compiler's own crates.
const RESERVED: [&str; 5] = ["test", "core", "std", "alloc", "proc_macro"];

/// Every reason `name` cannot name a Rust crate, in the order checked; none when it can.
pub(crate) fn crate_name_problems(name: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if name.is_empty() {
        problems.push("name cannot be empty".to_owned());
    }
    if name
        .chars()
        .next()
        .is_some_and(|first| !first.is_ascii_alphabetic() && first != '_')
    {
        problems.push("name must start with a letter or underscore".to_owned());
    }
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() && c != '_' && c != '-' {
            problems.push(format!(
                "invalid character '{c}': only letters, numbers, underscores, and hyphens are allowed"
            ));
        }
    }
    if RESERVED.contains(&name) {
        problems.push("this name is reserved".to_owned());
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crate_name_has_no_problem() {
        assert!(crate_name_problems("my-app_2").is_empty());
    }

    #[test]
    fn an_empty_name_is_a_problem() {
        assert_eq!(crate_name_problems(""), ["name cannot be empty"]);
    }

    #[test]
    fn a_leading_digit_is_a_problem() {
        assert_eq!(
            crate_name_problems("1bad"),
            ["name must start with a letter or underscore"]
        );
    }

    #[test]
    fn each_character_a_crate_name_cannot_hold_is_a_problem() {
        let problems = crate_name_problems("a b!");
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(
            problems[0].starts_with("invalid character ' '"),
            "{problems:?}"
        );
        assert!(
            problems[1].starts_with("invalid character '!'"),
            "{problems:?}"
        );
    }

    #[test]
    fn a_compiler_crate_name_is_a_problem() {
        assert_eq!(crate_name_problems("core"), ["this name is reserved"]);
    }
}
