use super::*;

fn make_url(_: &[u8], path: &str, _: &str) -> String {
    format!("blob:{path}")
}

#[test]
fn url_references_are_found_with_either_quote_or_none() {
    let refs = find_url_refs("url(a.png) URL(\"b.woff2\") uRl( 'c.svg' )");
    assert_eq!(refs.len(), 3);
    assert_eq!(refs[0].2, "a.png");
    assert_eq!(refs[1].2, "b.woff2");
    assert_eq!(refs[2].2, "c.svg");
}

#[test]
fn css_without_url_references_is_returned_unchanged() {
    let css = "body { color: red; }";
    assert_eq!(
        rewrite_css_urls(css, |_| None, make_url).as_deref(),
        Ok(css)
    );
}

#[test]
fn local_files_become_blob_urls_in_reverse_replacement_order() {
    let css = "@font-face{src:url('./a.woff2')}b{background:url(\"img/b.png\")}";
    let result = rewrite_css_urls(
        css,
        |path| Some(format!("bytes:{path}").into_bytes()),
        make_url,
    )
    .unwrap();
    assert_eq!(
        result,
        "@font-face{src:url(\"blob:a.woff2\")}b{background:url(\"blob:img/b.png\")}"
    );
}

#[test]
fn remote_urls_are_rejected_and_blob_data_are_kept() {
    let err = rewrite_css_urls("url(https://fonts/x.woff2)", |_| None, make_url);
    assert_eq!(
        err,
        Err("Remote font URL not allowed: https://fonts/x.woff2".to_owned())
    );
    let css = "a{background:url(blob:abc)}b{background:url(data:image/png;base64,AA)}";
    assert_eq!(
        rewrite_css_urls(css, |_| None, make_url).as_deref(),
        Ok(css)
    );
}

#[test]
fn missing_local_files_fail_the_rewrite() {
    let err = rewrite_css_urls("url(missing.svg)", |_| None, make_url);
    assert_eq!(
        err,
        Err("Font file not found in pack: missing.svg".to_owned())
    );
}
