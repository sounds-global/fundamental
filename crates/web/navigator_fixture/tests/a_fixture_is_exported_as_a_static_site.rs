//! The fixture's generated pages are written as a static site, as `fun export` writes an app's.

use std::fs::read_to_string;
use std::path::Path;

use fundamental::web::StaticExport;
use fundamental_navigator_fixture::Fixture;
use tempfile::tempdir;

fn page(out: &Path, file: &str) -> String {
    read_to_string(out.join(file)).unwrap_or_else(|error| panic!("no {file}: {error}"))
}

#[tokio::test]
async fn every_page_is_a_whole_document_in_a_folder_of_its_own() {
    let out = tempdir().expect("a folder");

    let report = Fixture::export(&StaticExport::to(out.path()))
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));

    assert!(
        report.pages.contains(&"/".to_owned()) && report.pages.contains(&"/second".to_owned()),
        "{report:?}"
    );
    let home = page(out.path(), "index.html");
    assert!(home.starts_with("<!DOCTYPE html>"), "{home}");
    assert!(home.contains("<h1>Home</h1>"), "{home}");
    assert!(home.contains("<nav"), "the page wears its layout: {home}");
    assert!(home.trim_end().ends_with("</html>"), "{home}");
    let record = page(out.path(), "records/ada/index.html");
    assert!(record.contains("<h1>A record</h1>"), "{record}");
}

#[tokio::test]
async fn the_bundle_the_pages_load_is_written_beside_them() {
    let out = tempdir().expect("a folder");

    Fixture::export(&StaticExport::to(out.path()))
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));

    let home = page(out.path(), "index.html");
    assert!(
        home.contains("data-bundle=\"/_fundamental/app.js"),
        "{home}"
    );
    assert!(out.path().join("_fundamental/app.js").is_file());
    assert!(out.path().join("_fundamental/app_bg.wasm").is_file());
}

#[tokio::test]
async fn a_page_that_captures_its_address_is_written_where_its_page_file_lists_it() {
    let out = tempdir().expect("a folder");

    let report = Fixture::export(&StaticExport::to(out.path()))
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));

    for person in ["ada", "grace"] {
        assert!(
            report.pages.contains(&format!("/people/{person}")),
            "{report:?}"
        );
        let written = page(out.path(), &format!("people/{person}/index.html"));
        assert!(written.contains("<h1>A person</h1>"), "{written}");
    }
}

#[tokio::test]
async fn a_page_that_leaves_itself_out_is_not_written() {
    let out = tempdir().expect("a folder");

    let report = Fixture::export(&StaticExport::to(out.path()))
        .await
        .unwrap_or_else(|error| panic!("{error:?}"));

    assert_eq!(report.left_out, ["/members"]);
    assert!(!out.path().join("members").exists());
}
