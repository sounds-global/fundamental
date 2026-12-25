//! [`label_eq`]: whether two labels are the same, where a constant is evaluated.

/// Whether `left` and `right` are the same label.
///
/// `str`'s own `==` cannot be called while a constant is evaluated, and the checks a derive
/// writes over a model's types are constants.
pub(super) const fn label_eq(left: &str, right: &str) -> bool {
    let (left, right) = (left.as_bytes(), right.as_bytes());
    if left.len() != right.len() {
        return false;
    }
    let mut at = 0;
    while at < left.len() {
        if left[at] != right[at] {
            return false;
        }
        at += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_label_is_equal_to_itself() {
        assert!(label_eq("employment", "employment"));
        assert!(label_eq("", ""));
    }

    #[test]
    fn a_prefix_or_another_label_is_not_equal() {
        assert!(!label_eq("employee", "employer"));
        assert!(!label_eq("employ", "employee"));
        assert!(!label_eq("employee", ""));
    }

    #[test]
    fn labels_are_compared_while_a_constant_is_evaluated() {
        const { assert!(label_eq("person", "person")) };
        const { assert!(!label_eq("person", "people")) };
    }
}
