#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

//! Layers on top of the [elide] toolkit. This crate wires elide's
//! per-modality analyzers, anonymizers, and orchestrator into a
//! stateless per-request document pipeline, driven by its own
//! request schemas ([`RequestContext`](provider::RequestContext), [`file`](mod@file)) and the
//! governance schema from [elide-schema].
//!
//! [elide]: https://github.com/nvisycom/elide
//! [elide-schema]: https://docs.rs/elide-schema
//!
//! ## Architecture
//!
//! Stateless redaction pipeline over [`elide`]. Bytes (or a
//! caller-owned path) go in, a detection report or redacted
//! bytes come out. No persistence, no HTTP, no long-running
//! background tasks. Hosts (a SaaS API, a Tauri app, a CLI, a
//! language SDK) embed this crate and layer whatever workflow,
//! storage, and multi-tenancy they need on top.
//!
//! - [`Engine`]: the entry point. Bundles the codec registry,
//!   the deployment's NER / LLM lineups, and the per-request
//!   orchestrator builder. The key for keyed operators (HMAC, AES)
//!   is the caller's, so it arrives per call on an
//!   [`AnonymizeRequest`].
//! - [`Engine::analyze`] and [`Engine::anonymize`] compile and
//!   run the full [`elide::Orchestrator`] against one document.
//!   Both take the caller's policies, analyze directly and
//!   anonymize on its [`AnonymizeRequest`]; each policy carries
//!   its own [`LabelScope`]s inline via [`Policy::scopes`].
//! - [`Audit`] carries the analyze → anonymize handoff: the
//!   report of what was found, the digest of the file it was found
//!   in, and the [`DocumentContext`](provider::DocumentContext)
//!   the caller asserted.
//! - [`Anonymized`] is what anonymize returns: the redacted file,
//!   elide's applied report, and the [`Certificate`] to hand over
//!   with the file.
//!
//! Ready-to-run policy sets for common regulatory postures
//! (HIPAA §164.514, GDPR Article 9, PCI DSS, CCPA / CPRA)
//! live in the sibling `elide-template` crate, re-exported here
//! as [`template`]. Each template carries a single
//! `Policy` (with inline [`LabelScope`]s) that a caller
//! hands to [`Engine::analyze`] / [`Engine::anonymize`] as a
//! one-element slice.
//!
//! [`LabelScope`]: elide_schema::policy::LabelScope
//! [`Policy::scopes`]: elide_schema::policy::Policy::scopes
//!
//! [`elide`]: elide

mod audit;
mod engine;
pub mod file;

/// The elide toolkit this runtime is built on, at the exact version
/// it was built with.
///
/// Re-exported whole rather than mirrored type by type. The
/// runtime's signatures speak elide's types — its reports, errors,
/// modalities, entities — and naming them through this path
/// guarantees they are the very types the engine returns. A host
/// that depends on elide itself must resolve the same version, or
/// Cargo builds two and their types do not meet.
pub use elide;
pub use elide_certificate::Certificate;

/// Rendering an [`Audit`] into a transport format.
///
/// Only what a caller needs to *export*: the traits and the table
/// selector. `elide_export`'s implementor-facing plumbing
/// (`write_rows`, `TableRows`) stays out — writing a new
/// `ExportCsv` impl means depending on that crate directly.
#[cfg(any(feature = "audit-csv", feature = "audit-json"))]
#[cfg_attr(docsrs, doc(cfg(any(feature = "audit-csv", feature = "audit-json"))))]
pub mod export {
    /// Whole-document export: blanket implemented for every
    /// [`Serialize`](serde::Serialize) type, so
    /// [`Audit`](crate::Audit) gains it from its own serialization.
    #[cfg(feature = "audit-json")]
    #[cfg_attr(docsrs, doc(cfg(feature = "audit-json")))]
    #[doc(inline)]
    pub use elide_export::ExportJson;
    /// Flat-table export: [`Audit`](crate::Audit) projects into one
    /// CSV table per [`Table`] variant.
    ///
    /// The `audit-zip` feature adds `ExportCsv::write_zip`, bundling
    /// every table into a single archive.
    #[cfg(feature = "audit-csv")]
    #[cfg_attr(docsrs, doc(cfg(feature = "audit-csv")))]
    #[doc(inline)]
    pub use elide_export::{ExportCsv, Table};
}

/// Certificates: what anonymize issues with a redacted file.
///
/// Re-exported whole, like [`provider`]. The engine takes the crate
/// without its `pdf` feature; a host that renders certificates
/// depends on it directly with the feature on.
#[doc(inline)]
pub use elide_certificate as certificate;
/// Providers: who does the detecting, and what a single request
/// carries into them.
///
/// Re-exported whole rather than name by name. The crate keeps its
/// internals private and re-exports a flat facade at its own root,
/// so there is no stutter to work around and no hand-maintained
/// import list here to drift out of step with it.
#[doc(inline)]
pub use elide_provider as provider;
/// Review: a reviewer's edits over an audit's detections — add,
/// retag, suppress, and the choices over hidden content.
///
/// Re-exported whole, like [`provider`]: elide reports what was
/// detected, and this is the layer it does not model.
#[doc(inline)]
pub use elide_review as review;
/// Governance: what happens to sensitive data, and the vocabulary
/// a request introduces.
///
/// Re-exported under its own name rather than as `policy`. The
/// crate holds two halves — [`policy`](governance::policy) for the
/// rules and [`recognition`](governance::recognition) for the
/// vocabulary — so aliasing the whole thing to one of them both
/// stutters (`policy::policy::Policy`) and puts the vocabulary
/// behind a module that has nothing to do with it.
#[doc(inline)]
pub use elide_schema as governance;
/// Templates: ready-to-run [`Policy`](governance::policy::Policy)
/// sets for common regulatory postures.
///
/// Re-exported whole, like [`provider`]: the crate keeps its
/// internals private and presents a flat facade at its own root,
/// so `template::Template` is the path either way and there is no
/// import list here to drift out of step with it. A caller picks a
/// posture (HIPAA, GDPR Article 9, PCI DSS, CCPA/CPRA) instead of
/// authoring the governance surface by hand.
#[doc(inline)]
pub use elide_template as template;

pub use self::audit::{
    Analyzed, Anonymized, Audit, RegisteredComponents, RegisteredEnricher, RegisteredRecognizer,
    Unhandled,
};
pub use self::engine::{AnonymizeRequest, Engine};
