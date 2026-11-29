//! `fun build wasm`: a `#[wasm_bindgen]` crate built into a scoped npm package with `wasm-pack`.

use std::fs::{read_to_string, write};
use std::path::Path;
use std::process::Command;

use clap::Args;
use serde_json::{Value, from_str, to_string_pretty};
use tracing::instrument;

use crate::helpers::Project;
use crate::ui::Ui;
use crate::{CliError, CliResult};

#[derive(Debug, Args)]
pub struct WasmArgs {
    /// The library crate's directory relative to the project root (e.g. `crates/acme_wallet_wasm`)
    #[arg(value_name = "CRATE_PATH")]
    crate_path: String,

    /// The `wasm-pack` target: `web`, `bundler`, `nodejs`, `no-modules`, or `deno`
    #[arg(long, default_value = "web")]
    target: String,

    /// The npm scope, without the leading `@` (e.g. `acme`)
    #[arg(long)]
    scope: Option<String>,

    /// The package name written into `pkg/package.json` (e.g. `@acme/wallet`); default the crate's
    #[arg(long)]
    npm_name: Option<String>,

    /// The `wasm-pack --out-name`, the js/wasm basename (e.g. `wallet`)
    #[arg(long)]
    out_name: Option<String>,

    /// Build with the unoptimized dev profile (`wasm-pack` defaults to release)
    #[arg(long)]
    dev: bool,
}

/// Execute `fun build wasm`: run `wasm-pack`, then rewrite the package name.
///
/// # Errors
/// [`CliError::Io`] if `wasm-pack` cannot be launched; [`CliError::FileIo`] if `package.json`
/// cannot be read or written; [`CliError::Json`] if it is not JSON or cannot be serialised again;
/// [`CliError::BuildFailed`] if `wasm-pack` exits non-zero.
pub(crate) fn run(args: WasmArgs, project: &Project, ui: &Ui) -> CliResult<()> {
    let crate_path = project.root().join(&args.crate_path);
    ui.section(format!("Building wasm package from {}", args.crate_path));
    ui.detail(format!("target: {}", args.target));

    let mut wasm_pack = Command::new("wasm-pack");
    wasm_pack
        .arg("build")
        .arg(&crate_path)
        .arg("--target")
        .arg(&args.target)
        .current_dir(project.root());
    if let Some(scope) = &args.scope {
        wasm_pack.arg("--scope").arg(scope);
    }
    if let Some(out_name) = &args.out_name {
        wasm_pack.arg("--out-name").arg(out_name);
    }
    if args.dev {
        wasm_pack.arg("--dev");
    }

    let status = wasm_pack.status().map_err(|e| CliError::Io {
        path: "wasm-pack".to_string(),
        reason: format!(
            "could not run wasm-pack — is it installed? (https://rustwasm.github.io/wasm-pack/): {e}"
        ),
    })?;
    if !status.success() {
        return Err(CliError::BuildFailed {
            code: status.code().unwrap_or(-1),
        });
    }

    if let Some(npm_name) = &args.npm_name {
        rewrite_package_name(&crate_path.join("pkg").join("package.json"), npm_name, ui)?;
    }

    ui.status(format!("done: {}/pkg", args.crate_path));
    Ok(())
}

/// Rewrite the `name` of a `wasm-pack`-generated `package.json`.
///
/// # Errors
/// [`CliError::FileIo`] if the file cannot be read or written, [`CliError::Json`] naming it if it
/// is not JSON or cannot be serialised again.
#[instrument(level = "debug", skip(ui), fields(path = %path.display()))]
fn rewrite_package_name(path: &Path, name: &str, ui: &Ui) -> CliResult<()> {
    let raw = read_to_string(path).map_err(|e| CliError::file_io(path, e))?;
    let mut manifest: Value = from_str(&raw).map_err(|e| CliError::json(path, e))?;
    manifest["name"] = Value::String(name.to_string());
    let mut serialized = to_string_pretty(&manifest).map_err(|e| CliError::json(path, e))?;
    serialized.push('\n');
    write(path, serialized).map_err(|e| CliError::file_io(path, e))?;
    ui.detail(format!("package name: {name}"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs::{read_to_string, write};

    use fundamental::core::Error as _;

    use super::rewrite_package_name;
    use crate::CliError;
    use crate::helpers::assert_file_io;
    use crate::ui::Ui;

    #[test]
    fn the_name_is_rewritten_in_place() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("package.json");
        write(&path, r#"{"name":"acme_wallet_wasm","version":"0.1.0"}"#).expect("write");

        rewrite_package_name(&path, "@acme/wallet", &Ui::new(true)).expect("rewritten");

        let text = read_to_string(&path).expect("read");
        assert!(text.contains(r#""name": "@acme/wallet""#), "{text}");
        assert!(text.contains(r#""version": "0.1.0""#), "{text}");
    }

    #[test]
    fn an_unreadable_package_json_is_a_file_io_error_naming_it() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("package.json");

        let err = rewrite_package_name(&path, "@acme/wallet", &Ui::new(true))
            .expect_err("no package.json");

        assert_file_io(&err, &path);
    }

    #[test]
    fn a_package_json_that_is_not_json_is_a_json_error_naming_it() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("package.json");
        write(&path, "{not json").expect("write");

        let err =
            rewrite_package_name(&path, "@acme/wallet", &Ui::new(true)).expect_err("not JSON");

        assert_eq!(err.error_code(), "CLI_104");
        assert!(
            matches!(&err, CliError::Json { path: named, .. } if *named == path.display().to_string()),
            "{err:?}"
        );
    }
}
