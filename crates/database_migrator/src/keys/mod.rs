//! `stale` and `reseal` in the migrate binary: the encrypted fields of the app's models, moved
//! to the keys they name today, so that an older key version can be retired.
//!
//! The binary is where this runs because it is where the models, the connections and the
//! app's configuration already meet. [`KeysArgs`] is what the two subcommands take,
//! [`ResealModels`] the models they run over, and [`key_manager`] the keys they open and seal
//! with when the app gives none of its own.

#[cfg(feature = "keys")]
mod key_manager;
mod keys_args;
mod keys_command_error;
mod reseal_engine;
#[cfg(feature = "keys")]
mod reseal_models;
#[cfg(feature = "keys")]
mod reseal_probe;
#[cfg(feature = "keys")]
mod reseal_through_repository;
#[cfg(feature = "keys")]
mod reseal_unreadable;
#[cfg(feature = "keys")]
mod resealable;

#[cfg(feature = "keys")]
pub use key_manager::key_manager;
pub use keys_args::KeysArgs;
pub use keys_command_error::KeysCommandError;
pub use reseal_engine::ResealEngine;
#[cfg(feature = "keys")]
pub use reseal_models::ResealModels;
#[cfg(feature = "keys")]
pub use reseal_probe::ResealProbe;
#[cfg(feature = "keys")]
pub use reseal_through_repository::ResealThroughRepository;
#[cfg(feature = "keys")]
pub use reseal_unreadable::ResealUnreadable;
