//! [`cause_codes`]: the codes of every coded error along an error's chain.

use std::error::Error as StdError;

use fundamental_core::AnyError;

/// The codes of every coded error in `error`'s chain, outermost first.
pub fn cause_codes(error: &AnyError) -> Vec<&'static str> {
    let mut codes = Vec::new();
    let mut link: Option<&(dyn StdError + 'static)> = Some(error);
    while let Some(current) = link {
        if let Some(carried) = current.downcast_ref::<AnyError>() {
            codes.push(carried.get().error_code());
        }
        link = current.source();
    }
    codes
}
