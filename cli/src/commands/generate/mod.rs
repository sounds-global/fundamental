//! `fun generate`: scaffold domain code into an existing project.

mod action;
mod action_template;
mod domain_module_file;
mod event;
mod event_subject;
mod event_template;
mod field;
mod input;
mod is_rust_identifier;
mod item_name;
mod message;
mod message_id;
mod message_source;
mod model;
mod model_name;
mod model_template;
mod mount_insert;
mod mount_kind;
mod mount_list;
mod mount_wiring;
mod mounted_item;
mod namespace;
mod namespace_template;
mod pascalize;
mod projection;
mod projection_source;
mod projection_template;
mod run;
mod slice;
mod slice_template;
mod source_language;
mod target_domain;
mod target_engine;

pub(crate) use input::{
    GenerateActionArgs, GenerateArgs, GenerateEventArgs, GenerateMessageArgs, GenerateModelArgs,
    GenerateNamespaceArgs, GenerateProjectionArgs, GenerateSliceArgs,
};
pub(crate) use run::run;

use domain_module_file::DomainModuleFile;
use event_subject::EventSubject;
use field::Field;
use input::GenerateCommand;
use is_rust_identifier::is_rust_identifier;
use item_name::ItemName;
use message_id::MessageId;
use message_source::MessageSource;
use model_name::ModelName;
use mount_insert::MountInsert;
use mount_kind::MountKind;
use mount_list::MountList;
use mount_wiring::MountWiring;
use mounted_item::MountedItem;
use pascalize::pascalize;
use projection_source::ProjectionSource;
use source_language::SourceLanguage;
use target_domain::target_domain;
use target_engine::target_engine;
