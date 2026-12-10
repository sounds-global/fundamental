//! Generates the fixture's page routes from `pages/`, as an app's own build script does.

fn main() -> std::process::ExitCode {
    fundamental_build::PagesBuild::run_build_script(fundamental_build::Hydration::Plain)
}
