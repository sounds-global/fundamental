/// The attributes whose value is an address: a link, a file a page loads, or where a form goes.
const ADDRESSES: [&str; 7] = [
    "href",
    "src",
    "action",
    "formaction",
    "poster",
    "data-bundle",
    "data-wasm",
];

/// The attributes whose value lists addresses, each with a descriptor, separated by commas.
const ADDRESS_LISTS: [&str; 2] = ["srcset", "imagesrcset"];

/// The elements whose content is text, never markup.
const RAW_TEXT: [&str; 4] = ["script", "style", "textarea", "title"];

/// `html` with `base` put before every address it names from the root of the site.
///
/// Only an attribute that holds an address is rewritten (`href`, `src`, `action`, `formaction`,
/// `poster`, `srcset`, `imagesrcset`, and the hydration bundle's `data-bundle` and `data-wasm`),
/// and only a value that starts with one `/`: an address with a scheme or a host, a relative
/// one and a fragment are left as they are, as are comments and the text of a script or style.
pub(crate) fn rebase_html(html: &str, base: &str) -> String {
    let mut out = String::with_capacity(html.len() + html.len() / 16);
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").map_or(rest.len(), |end| end + 3);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
            continue;
        }
        let name_len = rest[1..]
            .bytes()
            .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
            .count();
        if !rest[1..].starts_with(|first: char| first.is_ascii_alphabetic()) {
            // A closing tag, a doctype or a stray `<`: nothing in it names an address.
            out.push('<');
            rest = &rest[1..];
            continue;
        }
        let name = rest[1..=name_len].to_ascii_lowercase();
        out.push_str(&rest[..=name_len]);
        rest = rebase_attributes(&rest[1 + name_len..], base, &mut out);
        if RAW_TEXT.contains(&name.as_str()) {
            let end = closing_tag(rest, &name).unwrap_or(rest.len());
            out.push_str(&rest[..end]);
            rest = &rest[end..];
        }
    }
    out.push_str(rest);
    out
}

/// Writes the attributes `tag` starts with, through its closing `>`, and returns what follows it.
fn rebase_attributes<'a>(tag: &'a str, base: &str, out: &mut String) -> &'a str {
    let mut rest = tag;
    loop {
        let trimmed = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        out.push_str(&rest[..rest.len() - trimmed.len()]);
        rest = trimmed;
        if let Some(after) = rest.strip_prefix('>') {
            out.push('>');
            return after;
        }
        if rest.is_empty() {
            return rest;
        }
        let name_len = rest
            .find(|c: char| c.is_ascii_whitespace() || matches!(c, '=' | '>' | '/'))
            .unwrap_or(rest.len());
        // An attribute name is never empty here: `=` alone is written as it is.
        let name_len = name_len.max(1);
        let name = rest[..name_len].to_ascii_lowercase();
        out.push_str(&rest[..name_len]);
        rest = &rest[name_len..];

        let after_name = rest.trim_start_matches(|c: char| c.is_ascii_whitespace());
        let Some(after_equals) = after_name.strip_prefix('=') else {
            continue;
        };
        out.push('=');
        let value_start = after_equals.trim_start_matches(|c: char| c.is_ascii_whitespace());
        // `closed` is the quote that ends the value: none for an unquoted one, or one cut short.
        let (quote, value, closed, after_value) = match value_start.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let inner = &value_start[1..];
                match inner.find(quote) {
                    Some(end) => (Some(quote), &inner[..end], Some(quote), &inner[end + 1..]),
                    None => (Some(quote), inner, None, ""),
                }
            }
            _ => {
                let end = value_start
                    .find(|c: char| c.is_ascii_whitespace() || c == '>')
                    .unwrap_or(value_start.len());
                (None, &value_start[..end], None, &value_start[end..])
            }
        };
        out.extend(quote);
        push_value(&name, value, base, out);
        out.extend(closed);
        rest = after_value;
    }
}

/// Writes the `value` of the attribute `name`, each address it holds under `base`.
fn push_value(name: &str, value: &str, base: &str, out: &mut String) {
    if ADDRESSES.contains(&name) {
        push_rebased(value, base, out);
    } else if ADDRESS_LISTS.contains(&name) {
        for (index, candidate) in value.split(',').enumerate() {
            if index > 0 {
                out.push(',');
            }
            let address = candidate.trim_start();
            out.push_str(&candidate[..candidate.len() - address.len()]);
            push_rebased(address, base, out);
        }
    } else {
        out.push_str(value);
    }
}

/// Writes `address`, after `base` when it starts at the root of the site.
fn push_rebased(address: &str, base: &str, out: &mut String) {
    if address.starts_with('/') && !address.starts_with("//") {
        out.push_str(base);
    }
    out.push_str(address);
}

/// Where the closing tag of the raw text element `name` starts in `text`.
fn closing_tag(text: &str, name: &str) -> Option<usize> {
    let lowered = text.to_ascii_lowercase();
    lowered.find(&format!("</{name}"))
}

#[cfg(test)]
mod tests {
    use super::rebase_html;

    #[test]
    fn every_root_address_gets_the_base() {
        let html =
            r#"<a href="/about">About</a><img src="/logo.svg"><form action="/search"></form>"#;
        assert_eq!(
            rebase_html(html, "/docs"),
            r#"<a href="/docs/about">About</a><img src="/docs/logo.svg"><form action="/docs/search"></form>"#
        );
    }

    #[test]
    fn the_home_address_is_the_base_itself_with_its_slash() {
        assert_eq!(
            rebase_html(r#"<a href="/">Home</a>"#, "/docs"),
            r#"<a href="/docs/">Home</a>"#
        );
    }

    #[test]
    fn an_address_that_is_not_from_the_root_is_left_alone() {
        let html = r##"<a href="https://example.com/x"></a><a href="//cdn.example/x"></a><a href="#top"></a><a href="next"></a><a href="mailto:a@b.c"></a>"##;
        assert_eq!(rebase_html(html, "/docs"), html);
    }

    #[test]
    fn the_hydration_bundle_is_loaded_from_under_the_base() {
        let html = r#"<link rel="modulepreload" href="/_fundamental/app.js?v=1"><script type="module" data-fundamental-hydration data-bundle="/_fundamental/app.js?v=1" data-wasm="/_fundamental/app_bg.wasm">import("/untouched")</script>"#;
        assert_eq!(
            rebase_html(html, "/docs"),
            r#"<link rel="modulepreload" href="/docs/_fundamental/app.js?v=1"><script type="module" data-fundamental-hydration data-bundle="/docs/_fundamental/app.js?v=1" data-wasm="/docs/_fundamental/app_bg.wasm">import("/untouched")</script>"#
        );
    }

    #[test]
    fn every_candidate_of_a_source_set_gets_the_base() {
        assert_eq!(
            rebase_html(
                r#"<img srcset="/a.png 1x, /b.png 2x, https://x.test/c.png 3x">"#,
                "/docs"
            ),
            r#"<img srcset="/docs/a.png 1x, /docs/b.png 2x, https://x.test/c.png 3x">"#
        );
    }

    #[test]
    fn text_comments_and_other_attributes_are_not_addresses() {
        let html = r#"<!-- <a href="/x"> --><p title="/not/a/link" data-path="/x">href="/in/text"</p><style>a{background:url(/x.png)}</style><input value="/typed">"#;
        assert_eq!(rebase_html(html, "/docs"), html);
    }

    #[test]
    fn single_quoted_and_unquoted_values_are_rewritten_in_place() {
        assert_eq!(
            rebase_html("<a href='/a'></a><a href=/b class=x></a>", "/docs"),
            "<a href='/docs/a'></a><a href=/docs/b class=x></a>"
        );
    }

    #[test]
    fn a_document_with_text_beyond_ascii_keeps_it() {
        let html = r#"<p>café — “quoted” <a href="/café">naïve</a></p>"#;
        assert_eq!(
            rebase_html(html, "/docs"),
            r#"<p>café — “quoted” <a href="/docs/café">naïve</a></p>"#
        );
    }

    #[test]
    fn markup_cut_short_is_written_as_it_came() {
        for html in [
            "<a href=\"/x",
            "<a href=",
            "<a ",
            "<",
            "<!-- open",
            "<script>x",
        ] {
            let rebased = rebase_html(html, "/docs");
            assert_eq!(rebased.replace("/docs", ""), html, "{html}");
        }
    }
}
