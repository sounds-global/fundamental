//! Generates the fixture's page routes from `pages/`, as an app's own build script does.

use std::process::ExitCode;

use fundamental_build::{Hydration, PagesBuild};

fn main() -> ExitCode {
    PagesBuild::run_build_script(Hydration::Plain)
}
