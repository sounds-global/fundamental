//! [`StaticExportError`], what a static export refuses.

use std::io;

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
