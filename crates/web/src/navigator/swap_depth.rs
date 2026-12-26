/// Which slot of the page on screen a navigation replaces, counted from the outermost: the
/// outermost one whose key the incoming page does not share.
///
/// `None` when the two pages share no slot at all, so nothing of the page on screen is kept.
/// When every key is shared the innermost slot is replaced: the page itself, which may still
/// differ by its query. When one page is nested deeper than the other, the slot above the
/// first one they do not both have is replaced.
pub(crate) fn swap_depth(on_screen: &[&str], incoming: &[&str]) -> Option<usize> {
    let shared = on_screen
        .iter()
        .zip(incoming)
        .take_while(|(here, there)| here == there)
        .count();
    if shared == 0 {
        return None;
    }
    if shared < on_screen.len() && shared < incoming.len() {
        return Some(shared);
    }
    Some(shared - 1)
}

#[cfg(test)]
mod tests {
    use super::swap_depth;

    #[test]
    fn two_pages_in_one_layout_swap_the_page() {
        assert_eq!(swap_depth(&["root", "home"], &["root", "second"]), Some(1));
    }

    #[test]
    fn a_page_in_another_section_swaps_from_the_section_down() {
        assert_eq!(
            swap_depth(&["root", "teams", "list"], &["root", "docs", "intro"]),
            Some(1)
        );
    }

    #[test]
    fn the_same_page_swaps_its_innermost_slot() {
        assert_eq!(swap_depth(&["root", "list"], &["root", "list"]), Some(1));
        assert_eq!(swap_depth(&["list"], &["list"]), Some(0));
    }

    #[test]
    fn a_page_nested_deeper_or_shallower_swaps_the_last_slot_both_have() {
        assert_eq!(swap_depth(&["root", "home"], &["root"]), Some(0));
        assert_eq!(swap_depth(&["root"], &["root", "home"]), Some(0));
    }

    #[test]
    fn pages_that_share_no_slot_keep_nothing() {
        assert_eq!(swap_depth(&["root", "home"], &["other", "home"]), None);
        assert_eq!(swap_depth(&[], &["root"]), None);
        assert_eq!(swap_depth(&["root"], &[]), None);
    }
}
