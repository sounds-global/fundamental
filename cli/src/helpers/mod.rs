//! Shared helpers for command handlers.

mod app_bin;
mod app_domain_feature_edit;
mod app_domains;
mod ask_app_feature;
#[cfg(test)]
mod assert_file_io;
#[cfg(test)]
mod assert_not_a_table;
#[cfg(test)]
mod assert_span;
mod cargo_metadata;
mod cargo_target_dir;
mod command_entry;
mod command_index;
mod command_source;
mod crate_manifest;
mod crate_name_problems;
mod create_parent_dirs;
mod dependency_source;
mod dependency_table;
mod domain_addition;
mod domain_cargo_feature;
mod domain_content;
mod domain_content_home;
mod domain_crate;
mod domain_dependency;
mod domain_entry;
mod domain_feature;
mod domain_listing;
mod domain_messages;
mod domain_module;
mod domain_name;
mod domain_namespaces;
mod domain_provision;
#[cfg(test)]
mod domains_project;
mod ensure_re_exported_module;
mod existing_domain;
mod existing_file_refusal;
mod feature_list_edit;
mod feature_list_growth;
mod git;
mod git_command;
mod glob_of;
mod init_git;
#[cfg(test)]
mod lines_at_level;
#[cfg(test)]
mod logged;
mod main_bin;
mod manifest;
mod manifest_command;
mod messages_part;
mod metadata_failure;
mod migration_stub;
mod module_check;
mod module_decl;
mod module_scan;
mod module_source;
mod mount;
mod mount_sources;
mod mounted_names;
mod names_file;
mod namespace_command;
mod not_a_table;
mod pinned_cargo_metadata;
mod program;
mod project;
mod quoted_list;
mod read_if_present;
mod read_metadata;
mod record_names;
mod refuse_existing_file;
mod resolved_cargo_metadata;
mod sanitize_crate_name;
mod scaffolded_contents;
mod serving_apps;
#[cfg(test)]
mod shop_project;
mod staged_domains;
mod stored_name;
mod target_directory;
mod unknown_mount;
mod worker_sample;
mod workspace_manifest;
mod write_file;
mod write_new_file;

pub(crate) use app_bin::{bin_names, resolve_app_bin};
pub(crate) use app_domain_feature_edit::AppDomainFeatureEdit;
pub(crate) use app_domains::AppDomains;
pub(crate) use ask_app_feature::ask_app_feature;
#[cfg(test)]
pub(crate) use assert_file_io::assert_file_io;
#[cfg(test)]
pub(crate) use assert_not_a_table::assert_not_a_table;
#[cfg(test)]
pub(crate) use assert_span::assert_span;
pub(crate) use cargo_metadata::cargo_metadata;
pub(crate) use cargo_target_dir::cargo_target_dir;
pub(crate) use command_entry::CommandEntry;
pub(crate) use command_index::CommandIndex;
pub(crate) use command_source::CommandSource;
pub(crate) use crate_manifest::CrateManifest;
pub(crate) use crate_name_problems::crate_name_problems;
pub(crate) use create_parent_dirs::create_parent_dirs;
pub(crate) use dependency_source::DependencySource;
pub(crate) use dependency_table::DependencyTable;
pub(crate) use domain_addition::DomainAddition;
pub(crate) use domain_cargo_feature::DomainCargoFeature;
pub(crate) use domain_content::DomainContent;
pub(crate) use domain_content_home::DomainContentHome;
pub(crate) use domain_crate::DomainCrate;
pub(crate) use domain_dependency::{DomainDependency, FUNDAMENTAL_GIT, OFF_WASM};
pub(crate) use domain_entry::DomainEntry;
pub(crate) use domain_feature::DomainFeature;
pub(crate) use domain_listing::DomainListing;
pub(crate) use domain_messages::DomainMessages;
pub(crate) use domain_module::DomainModule;
pub(crate) use domain_name::DomainName;
pub(crate) use domain_namespaces::domain_namespaces;
pub(crate) use domain_provision::DomainProvision;
#[cfg(test)]
pub(crate) use domains_project::DomainsProject;
pub(crate) use ensure_re_exported_module::ensure_re_exported_module;
pub(crate) use existing_domain::ExistingDomain;
pub(crate) use existing_file_refusal::ExistingFileRefusal;
pub(crate) use feature_list_edit::FeatureListEdit;
pub(crate) use feature_list_growth::FeatureListGrowth;
pub(crate) use fundamental_stored_names::StoredNameKind;
pub(crate) use git::git;
pub(crate) use git_command::git_command;
pub(crate) use glob_of::glob_of;
pub(crate) use init_git::init_git;
#[cfg(test)]
pub(crate) use lines_at_level::lines_at_level;
#[cfg(test)]
pub(crate) use logged::logged;
pub(crate) use main_bin::resolve_main_bin;
pub(crate) use manifest::Manifest;
pub(crate) use manifest_command::ManifestCommand;
pub(crate) use messages_part::MessagesPart;
pub(crate) use metadata_failure::MetadataFailure;
pub(crate) use migration_stub::{down_stub, up_stub};
pub(crate) use module_check::ModuleCheck;
pub(crate) use module_decl::ensure_module_decl;
pub(crate) use module_scan::ModuleScan;
pub(crate) use module_source::ModuleSource;
pub(crate) use mounted_names::MountedNames;
pub(crate) use names_file::NamesFile;
pub(crate) use namespace_command::NamespaceCommand;
pub(crate) use not_a_table::not_a_table;
pub(crate) use pinned_cargo_metadata::pinned_cargo_metadata;
pub(crate) use program::{capture_program, run_program, spawn_failure_as};
pub(crate) use project::Project;
pub(crate) use quoted_list::quoted_list;
pub(crate) use read_if_present::read_if_present;
pub(crate) use record_names::record_names;
pub(crate) use refuse_existing_file::refuse_existing_file;
pub(crate) use resolved_cargo_metadata::resolved_cargo_metadata;
pub(crate) use sanitize_crate_name::sanitize_crate_name;
pub(crate) use scaffolded_contents::ScaffoldedContents;
pub(crate) use serving_apps::ServingApps;
#[cfg(test)]
pub(crate) use shop_project::ShopProject;
pub(crate) use staged_domains::StagedDomains;
pub(crate) use stored_name::StoredName;
pub(crate) use target_directory::target_directory;
pub(crate) use unknown_mount::UnknownMount;
pub(crate) use worker_sample::WorkerSample;
pub(crate) use workspace_manifest::{SqlxSqlitePatch, WorkspaceManifest};
pub(crate) use write_file::write_file;
pub(crate) use write_new_file::write_new_file;
