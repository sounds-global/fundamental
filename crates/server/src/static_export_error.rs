//! [`StaticExportError`], what a static export refuses.

use std::io;

use fundamental_core::AnyError;
use fundamental_macros::Error;

/// Why a [`StaticExport`](crate::StaticExport) wrote no finished folder.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum StaticExportError {
    /// A page answered something other than `200`: a redirect, a refusal or a failure.
    #[error(
        code = "EXPORT_001",
        message = "the page at {address} answered {status} and cannot be exported",
        status = 500
    )]
    PageRefused {
        /// The address that was rendered.
        address: String,
        /// The status the page answered.
        status: u16,
    },

    /// An address names no file inside the output folder: an empty, `.` or `..` segment, or one
    /// holding a separator.
    #[error(
        code = "EXPORT_002",
        message = "the address {address} names no file a static export can write",
        status = 500
    )]
    AddressUnwritable {
        /// The address that was refused.
        address: String,
    },

    /// A page whose template captures part of its address lists none of its addresses.
    #[error(
        code = "EXPORT_004",
        message = "the page {route} captures part of its address and lists none: export `static_params` from its page file, or leave it out with `pub const STATIC_EXPORT: bool = false;`",
        status = 500
    )]
    DynamicRouteUnlisted {
        /// The route's template.
        route: String,
    },

    /// A page's list of its addresses failed.
    #[error(
        code = "EXPORT_005",
        message = "the page {route} could not list its addresses",
        status = 500
    )]
    ListingFailed {
        /// The route's template.
        route: String,
        /// Why the list failed.
        #[source]
        source: AnyError,
    },

    /// A page listed an address that does not fill its template: too few or too many values,
    /// an empty one, or one holding a `/` where the template captures one segment.
    #[error(
        code = "EXPORT_006",
        message = "the page {route} listed {given}, which does not fill its {captures} capture(s)",
        status = 500
    )]
    ParamsMismatch {
        /// The route's template.
        route: String,
        /// How many values the template captures.
        captures: usize,
        /// The values listed, as written.
        given: String,
    },

    /// A page is shown only to a signed-in reader, and a static export has none.
    #[error(
        code = "EXPORT_007",
        message = "the page at {address} needs a request (it answered {status}): a static export has no reader to sign in; leave the page out with `pub const STATIC_EXPORT: bool = false;`",
        status = 500
    )]
    NeedsRequest {
        /// The address, or the route's template when no address was rendered.
        address: String,
        /// The status the page answered, or would: `401` or `403`.
        status: u16,
    },

    /// A page's `static_params` takes a state the router does not serve.
    #[error(
        code = "EXPORT_008",
        message = "a page lists its addresses from {expected}, and the router serves {served}",
        status = 500
    )]
    StateMismatch {
        /// The type the page's lister takes.
        expected: &'static str,
        /// The router's state type.
        served: &'static str,
    },

    /// A base path is not a path a site can be served under.
    #[error(
        code = "EXPORT_009",
        message = "the base path {base} is not one a site can be served under: start it with `/` and spell each segment in letters, digits, `-`, `.`, `_` and `~`",
        status = 500
    )]
    BasePathInvalid {
        /// The base path as it was given.
        base: String,
    },

    /// A file or folder of the export could not be written or read.
    #[error(
        code = "EXPORT_003",
        message = "the export could not write {path}",
        status = 500
    )]
    Io {
        /// The file or folder.
        path: String,
        /// What the file system answered.
        #[source]
        source: io::Error,
    },
}
