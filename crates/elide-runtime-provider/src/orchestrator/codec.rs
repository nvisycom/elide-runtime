//! [`CodecParams`]: how a document's bytes are turned into content.
//!
//! Separate from [`DocumentContext`] because the two feed different
//! subsystems: this drives the codec, that drives recognition.
//! Recorded on the audit all the same, because anonymize must decode
//! the document exactly as analyze did — entity offsets are stored
//! against the first decode, and a differently-rendered second one
//! would not line up.
//!
//! [`DocumentContext`]: elide_runtime_core::DocumentContext

use elide_pdf::primitive::RasterMode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How the codec decodes this document: raster mode, CSV header and delimiter.
///
/// Defaults to the codec's own behavior, so a caller with no
/// opinion passes [`CodecParams::default`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[derive(Serialize, Deserialize, JsonSchema)]
#[schemars(
    description = "How the codec decodes this document: raster mode, CSV header and \
    delimiter. Every field defaults to the codec's own behavior, so a caller with no \
    opinion leaves it out."
)]
#[serde(default, deny_unknown_fields)]
pub struct CodecParams {
    /// How container formats carrying both a text layer and page
    /// images treat OCR.
    ///
    /// Defaults to [`auto`](RasterMode::Auto), the codec's own behavior.
    pub raster_mode: RasterMode,
    /// Whether a CSV's first row is its header.
    ///
    /// Defaults to `true`, the codec's own behavior. A header row
    /// gains column-name context hints for the data below it, but
    /// is protected from a row-drop redaction — so a *headerless*
    /// file needs `false`, or its first row of real data cannot be
    /// dropped.
    pub csv_has_headers: bool,
    /// The CSV field separator, or [`None`] to auto-detect it.
    ///
    /// Defaults to [`None`], the codec's own behavior. Detection
    /// falls back to a comma when nothing stands out, which can
    /// misread a TSV or semicolon-delimited file, so pass the byte
    /// when the format is known.
    #[schemars(
        description = "The CSV field separator, as a byte. Absent or `null` by default, and the \
        codec detects it, falling back to a comma when nothing stands out. That can misread \
        a TSV or semicolon-delimited file, so pass the byte when the format is known."
    )]
    pub csv_delimiter: Option<u8>,
}

impl Default for CodecParams {
    /// Every codec at the behavior it has when nothing is
    /// configured.
    ///
    /// Written out rather than derived: `csv_has_headers` defaults
    /// to `true` (the codec treats a first row as a header), which
    /// `bool`'s own `Default` of `false` would invert — silently
    /// turning every CSV's header into a droppable data row.
    fn default() -> Self {
        Self {
            raster_mode: RasterMode::default(),
            csv_has_headers: true,
            csv_delimiter: None,
        }
    }
}

impl CodecParams {
    /// Params leaving every codec at its default.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The same params, with `mode` deciding how text-and-image formats
    /// treat OCR.
    #[must_use]
    pub fn with_raster_mode(mut self, mode: RasterMode) -> Self {
        self.raster_mode = mode;
        self
    }

    /// The same params, reading CSV with or without a header row.
    #[must_use]
    pub fn with_csv_has_headers(mut self, has_headers: bool) -> Self {
        self.csv_has_headers = has_headers;
        self
    }

    /// The same params, reading CSV with an explicit `delimiter`.
    #[must_use]
    pub fn with_csv_delimiter(mut self, delimiter: u8) -> Self {
        self.csv_delimiter = Some(delimiter);
        self
    }

    /// Whether these params leave every registered format at its
    /// default.
    ///
    /// The decode path uses this to decide whether a request can
    /// share the prebuilt registry or has to rebuild one.
    #[must_use]
    pub fn uses_default_formats(&self) -> bool {
        *self == Self::default()
    }
}
