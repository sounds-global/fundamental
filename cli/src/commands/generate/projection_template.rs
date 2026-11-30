//! Rendering of a generated projection source file.

use super::{ItemName, ProjectionSource};

/// The domain crate's `src/projections/<snake>.rs` source for `name`: the `<Pascal>Row`
/// projection model and the `#[projection]` handler that recomputes it when a row of one of
/// `sources` changes.
///
/// The model is syncable, so devices pull its rows like any slice's; the handler starts empty,
/// with what it reads and returns spelled out beside it. The handler is `pub` because the marker
/// `#[projection]` emits takes its visibility, and an app's `mount_projections!` names the marker.
pub(super) fn projection_template(name: &ItemName, sources: &[ProjectionSource]) -> String {
    let (snake, pascal) = (name.snake(), name.pascal());
    let paths: Vec<&str> = sources.iter().map(ProjectionSource::path).collect();
    let listed = paths
        .iter()
        .map(|path| format!("`{path}`"))
        .collect::<Vec<_>>()
        .join(", ");
    let sources = paths.join(", ");
    format!(
        "//! The `{snake}` projection: its `{pascal}Row` model and the handler that recomputes it.\n\n\
         use fundamental::Model;\n\
         use fundamental::projection;\n\n\
         /// The `{pascal}Row` projection model: a read model the sync server keeps fresh.\n\
         #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize, Model)]\n\
         #[model(offline, syncable, table = \"{snake}\")]\n\
         pub struct {pascal}Row {{\n\
         \x20   /// Primary key.\n\
         \x20   #[model(id)]\n\
         \x20   pub id: String,\n\
         \x20   /// The owning principal — the column devices sync this projection's rows by.\n\
         \x20   #[model(owner)]\n\
         \x20   pub owner_id: String,\n\
         }}\n\n\
         /// Recomputes the `{snake}` projection when a row of a source changes: {listed}.\n\
         #[projection({pascal}Row, sources({sources}), \"{snake}\")]\n\
         pub async fn {snake}(\n\
         \x20   _ctx: ProjectionContext,\n\
         \x20   _change: SyncChange,\n\
         ) -> Result<Vec<ProjectionUpdate>, ProjectionError> {{\n\
         \x20   // Read the rows the change affects with `_ctx.read::<Source>(&[Filter::eq(..)])`, then\n\
         \x20   // return a `ProjectionUpdate::upsert` for each `{pascal}Row` to write and a\n\
         \x20   // `ProjectionUpdate::tombstone` for each to remove.\n\
         \x20   Ok(Vec::new())\n\
         }}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary() -> ItemName {
        ItemName::parse("summary").unwrap()
    }

    fn sources(values: &[&str]) -> Vec<ProjectionSource> {
        values
            .iter()
            .map(|value| ProjectionSource::parse(value).unwrap())
            .collect()
    }

    #[test]
    fn the_projection_names_its_model_its_sources_and_its_name() {
        let src = projection_template(&summary(), &sources(&["slices::MineRow"]));
        assert!(
            src.contains("#[projection(SummaryRow, sources(crate::slices::MineRow), \"summary\")]"),
            "{src}"
        );
    }

    #[test]
    fn several_sources_are_each_listed() {
        let src = projection_template(&summary(), &sources(&["slices::MineRow", "Message"]));
        assert!(
            src.contains("sources(crate::slices::MineRow, crate::Message)"),
            "{src}"
        );
        assert!(
            src.contains("a source changes: `crate::slices::MineRow`, `crate::Message`."),
            "{src}"
        );
    }

    #[test]
    fn the_model_is_a_syncable_table_keyed_on_an_id_with_an_owner() {
        let src = projection_template(&summary(), &sources(&["Message"]));
        assert!(
            src.contains(
                "#[model(offline, syncable, table = \"summary\")]\npub struct SummaryRow {"
            ),
            "{src}"
        );
        assert!(src.contains("#[model(id)]\n    pub id: String,"), "{src}");
        assert!(
            src.contains("#[model(owner)]\n    pub owner_id: String,"),
            "{src}"
        );
    }

    #[test]
    fn the_handler_is_public_so_an_app_can_mount_its_marker() {
        let src = projection_template(&summary(), &sources(&["Message"]));
        assert!(src.contains("pub async fn summary(\n"), "{src}");
    }

    #[test]
    fn the_generated_source_parses() {
        let src = projection_template(&summary(), &sources(&["slices::MineRow", "Message"]));
        syn::parse_file(&src).expect("generated projection source must parse");
    }

    #[test]
    fn the_file_holds_no_gate_of_its_own() {
        let src = projection_template(&summary(), &sources(&["Message"]));
        assert!(!src.contains("cfg"), "{src}");
    }
}
