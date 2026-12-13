//! Rendering a [`PendingReport`] or an [`AnonymizedDocument`] as CSV tables.
//!
//! CSV has no nesting, so one value becomes several flat relations that join on
//! [`Table::JOIN_KEY`]. A caller picks one table, iterates
//! [`ExportCsv::TABLES`] to write them all, or bundles them into a zip archive
//! with the `export-zip` feature.
//!
//! JSON needs no exporter: both values are `Serialize`, so `serde_json` writes
//! them whole, and a [`PendingReport`] reads back through [`Schema::read`].
//!
//! [`PendingReport`]: crate::PendingReport
//! [`AnonymizedDocument`]: crate::AnonymizedDocument
//! [`Schema::read`]: elide::schema::Schema::read

use elide::{Error, ErrorKind};

mod csv;
mod tables;

pub(crate) use self::csv::write_rows;
pub use self::csv::{ExportCsv, Table};

/// Wrap a failure as a [`Processing`] error, the kind every export failure
/// surfaces as.
///
/// [`Processing`]: ErrorKind::Processing
pub(crate) fn export_failed(format: &str, err: impl std::fmt::Display) -> Error {
    Error::new(
        ErrorKind::Processing,
        format!("{format} export failed: {err}"),
    )
}
