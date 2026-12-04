//! File types: the codec's input, a file's digest, and the salt that seals it.
//!
//! [`Document`] is the in-memory codec input; [`Sha256`] is how a
//! file is identified outside the engine; and [`Salt`] is what a
//! certificate seals the original's digest with.
//!
//! The engine never stores a file. Where a host keeps the bytes,
//! and what it records about them, is the host's own concern.

mod document;

pub use elide_runtime_core::{Salt, Sha256};

pub use self::document::Document;
