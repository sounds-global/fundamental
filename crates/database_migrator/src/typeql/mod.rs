//! TypeDB in the migrate binary: the models are a
//! [`TypeqlSchema`](fundamental_typeql::migration::TypeqlSchema), the files are TypeQL, and the
//! ledger is in the database itself.

mod runner;
mod typeql_check;
mod typeql_command_error;
mod typeql_status;
mod typeql_status_entry;

pub use typeql_check::TypeqlCheck;
pub use typeql_command_error::TypeqlCommandError;
pub use typeql_status::TypeqlStatus;
pub use typeql_status_entry::TypeqlStatusEntry;
