/// `css` with `base` put before every `url(...)` that names a file from the root of the site.
///
/// A URL with a scheme or a host, a relative one and a `data:` one are left as they are.
pub(crate) fn rebase_css(css: &str, base: &str) -> String {
    const URL: &str = "url(";
    let mut out = String::with_capacity(css.len() + css.len() / 32);
    let mut rest = css;
    while let Some(at) = rest.find(URL) {
        let (before, after) = rest.split_at(at + URL.len());
        out.push_str(before);
        let address = after.trim_start_matches(|c: char| c.is_ascii_whitespace());
        let address = address.strip_prefix(['"', '\'']).unwrap_or(address);
        out.push_str(&after[..after.len() - address.len()]);
        if address.starts_with('/') && !address.starts_with("//") {
            out.push_str(base);
        }
        rest = address;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::rebase_css;

    #[test]
    fn a_root_url_gets_the_base_however_it_is_quoted() {
        assert_eq!(
            rebase_css(
                "a{src:url(/f/a.woff2?v=1)}b{src:url(\"/f/b.woff2\")}c{src:url( '/f/c.woff2' )}",
                "/docs"
            ),
            "a{src:url(/docs/f/a.woff2?v=1)}b{src:url(\"/docs/f/b.woff2\")}c{src:url( '/docs/f/c.woff2' )}"
        );
    }

    #[test]
    fn any_other_url_is_left_alone() {
        let css = "a{background:url(data:image/png;base64,AAAA)}b{src:url(https://x.test/f.woff2)}c{src:url(//x.test/f)}d{src:url(f.woff2)}";
        assert_eq!(rebase_css(css, "/docs"), css);
    }

    #[test]
    fn a_stylesheet_naming_no_url_is_unchanged() {
        assert_eq!(rebase_css("body{margin:0}", "/docs"), "body{margin:0}");
        assert_eq!(rebase_css("a{src:url(", "/docs"), "a{src:url(");
    }
}
