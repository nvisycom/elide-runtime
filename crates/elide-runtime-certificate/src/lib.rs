#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

//! [`Certificate`]: what anonymize withheld from a document, what it left
//! visible, and why, with the files, the report, and the policies it vouches
//! for.
//!
//! The engine's anonymize issues it, reading each finding off the applied
//! report: whether the output hides it, on what decision, and who reviewed it.
//! elide says whether one entity is withheld; what a certificate shows of it,
//! and how, is the runtime's.
//!
//! With the `pdf` feature, on by default, a certificate renders as a PDF/A-2b
//! summary, usually one page, on a host's letterhead. The types alone depend on
//! nothing heavier than elide; the engine takes them with the feature off, so a
//! host that never hands out a PDF never compiles a typesetter.

mod activity;
mod decision;
mod finding;
#[cfg(test)]
mod fixture;
#[cfg(feature = "pdf")]
mod pdf;
mod record;
mod status;
mod stripped;

pub use self::activity::{CertificateActivity, CertificateActivityKind, HistoryEvent};
pub use self::decision::{Decision, DecisionKind};
pub use self::finding::{Disclosed, Disclosure, Finding, Withheld};
#[cfg(feature = "pdf")]
#[cfg_attr(docsrs, doc(cfg(feature = "pdf")))]
pub use self::pdf::{Letterhead, Logo};
pub use self::record::{Certificate, DocumentRecord, HiddenCount, PolicyRecord, ReportRecord};
pub use self::status::{CertificateApproval, CertificateStatus};
pub use self::stripped::Stripped;
