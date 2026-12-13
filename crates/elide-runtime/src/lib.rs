#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

//! Layers on top of the [elide] toolkit. This crate wires elide's
//! per-modality analyzers, anonymizers, and orchestrator into a
//! stateless engine that runs one document per call, driven by a
//! [`RequestContext`](provider::RequestContext), a
//! [`Document`](file::Document), and the policies from
//! [elide-runtime-governance].
//!
//! [elide]: elide
//! [elide-runtime-governance]: elide_runtime_governance
//!
//! ## Architecture
//!
//! Stateless redaction over [`elide`]. Bytes go in, an audit of
//! what was found or the redacted bytes come out. No persistence, no HTTP, no long-running
//! background tasks. Hosts (a SaaS API, a Tauri app, a CLI, a
//! language SDK) embed this crate and layer whatever workflow,
//! storage, and multi-tenancy they need on top.
//!
//! - [`Engine`]: the entry point, over a
//!   [`Provider`](provider::Provider) built from the deployment:
//!   its codecs, its recognizer and enricher lineups, and the
//!   orchestrator each call runs. The key for keyed operators (HMAC,
//!   AES) is the caller's, so it arrives per call on an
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
//!   elide's applied report, and the [`DocumentCertificate`] to hand over
//!   with the file.
//!
//! Ready-to-run policy sets for common regulatory postures
//! (HIPAA §164.514, GDPR Article 9, PCI DSS, CCPA / CPRA)
//! live in the sibling `elide-runtime-template` crate, re-exported here
//! as [`template`]. Each template carries a single
//! `Policy` (with inline [`LabelScope`]s) that a caller
//! hands to [`Engine::analyze`] / [`Engine::anonymize`] as a
//! one-element slice.
//!
//! [`LabelScope`]: elide_runtime_governance::policy::LabelScope
//! [`Policy::scopes`]: elide_runtime_governance::policy::Policy::scopes
//!
//! [`elide`]: elide
//! [`DocumentCertificate`]: certificate::DocumentCertificate

mod audit;
mod engine;
#[cfg(any(feature = "audit-csv", feature = "audit-json"))]
#[cfg_attr(docsrs, doc(cfg(any(feature = "audit-csv", feature = "audit-json"))))]
pub mod export;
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
/// Certificates: what anonymize issues with a redacted file.
///
/// Re-exported whole, like [`provider`]. The engine only issues
/// certificates; a host that renders them as PDFs turns on the
/// `certificate-pdf` feature (and `certificate-noto` for names in
/// non-Latin scripts).
#[doc(inline)]
pub use elide_runtime_certificate as certificate;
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
pub use elide_runtime_governance as governance;
/// Providers: who does the detecting, and what a single request
/// carries into them.
///
/// Re-exported whole rather than name by name. The crate keeps its
/// internals private and re-exports a flat facade at its own root,
/// so there is no stutter to work around and no hand-maintained
/// import list here to drift out of step with it.
#[doc(inline)]
pub use elide_runtime_provider as provider;
/// Review: a reviewer's edits over an audit's detections and hidden content.
///
/// A reviewer adds, retags, and suppresses detections, and makes the
/// choices over hidden content. A review screen reads a report through
/// its [`ReportSummary`](elide_runtime_review::ReportSummary): the
/// entities without their trails.
///
/// Re-exported whole, like [`provider`]: elide reports what was
/// detected, and this is the layer it does not model.
#[doc(inline)]
pub use elide_runtime_review as review;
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
pub use elide_runtime_template as template;

pub use self::audit::{Audit, Replay, Source, Unhandled};
pub use self::engine::{
    Analyzed, AnonymizeRequest, Anonymized, Engine, RegisteredComponent, RegisteredComponents,
};
