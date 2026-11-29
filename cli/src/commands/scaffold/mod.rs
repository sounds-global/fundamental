//! Scaffolding shared by `fun new`, `fun add app` and `fun generate`: name, prompts, and flag/prompt/default resolution.

mod app_surfaces;
mod project_name;
mod project_plan;
mod prompts;
mod resolve;

pub(crate) use app_surfaces::AppSurfaces;
pub(crate) use project_name::ProjectName;
pub(crate) use project_plan::{DEFAULT_SOCKET_PORT, ProjectPlan};
pub(crate) use prompts::ScaffoldPrompts;
pub(crate) use resolve::PlanResolver;
