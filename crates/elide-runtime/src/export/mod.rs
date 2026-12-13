//! Rendering an [`Audit`] into a transport format.
//!
//! Two formats, two traits, because they answer different questions:
//!
//! - [`ExportJson`] writes one document, whole. Every field, every entity's
//!   provenance chain, nested as it is in memory. The canonical export: what a
//!   caller reaches for to persist an audit and post it back later.
//! - [`ExportCsv`] writes *tables*. CSV has no nesting, so one audit becomes
//!   several flat relations that join on [`Table::JOIN_KEY`]. A caller picks
//!   one table, iterates [`ExportCsv::TABLES`] to write them all, or bundles
//!   them into a zip archive.
//!
//! Each format is self-contained in its own module behind its own feature, so a
//! caller who wants only one pays for only one.
//!
//! [`Audit`]: crate::Audit

#[cfg(any(feature = "audit-json", feature = "audit-csv"))]
use elide::{Error, ErrorKind};

#[cfg(feature = "audit-csv")]
mod csv;
#[cfg(feature = "audit-json")]
mod json;
#[cfg(feature = "audit-csv")]
mod tables;

#[cfg(feature = "audit-csv")]
pub(crate) use self::csv::write_rows;
#[cfg(feature = "audit-csv")]
#[cfg_attr(docsrs, doc(cfg(feature = "audit-csv")))]
pub use self::csv::{ExportCsv, Table};
#[cfg(feature = "audit-json")]
#[cfg_attr(docsrs, doc(cfg(feature = "audit-json")))]
pub use self::json::ExportJson;

/// Wrap a failure as a [`Processing`] error, the kind every export failure
/// surfaces as.
///
/// Shared by both formats so a caller matches one error kind whichever they
/// used.
///
/// [`Processing`]: ErrorKind::Processing
#[cfg(any(feature = "audit-json", feature = "audit-csv"))]
pub(crate) fn export_failed(format: &str, err: impl std::fmt::Display) -> Error {
    Error::new(
        ErrorKind::Processing,
        format!("{format} export failed: {err}"),
    )
}
