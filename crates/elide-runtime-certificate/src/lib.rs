#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

//! [`DocumentCertificate`]: what anonymize withheld from a document, with
//! what only the runtime knows about the run around it.
//!
//! elide's own certificate, [`elide::certificate::Certificate`], is read from
//! an applied report and says only what that report can back: each
//! finding withheld or left visible, why, and who reviewed it. What
//! the report cannot know — which files went in and came out, which
//! policies ran, what the caller asserted — is left to the
//! deployment around it. This is that layer, filled in by the
//! engine's anonymize, so a certificate names the files it vouches
//! for and the policies it ran under.
//!
//! With the `pdf` feature, on by default, a certificate renders as a
//! PDF/A-2b summary, usually one page, on a host's letterhead.
//! The types alone depend on nothing heavier than elide; the engine
//! takes them with the feature off, so a host that never hands out a
//! PDF never compiles a typesetter.

mod activity;
#[cfg(test)]
mod fixture;
#[cfg(feature = "pdf")]
mod pdf;
mod record;
mod status;

pub use self::activity::{CertificateActivity, CertificateActivityKind, HistoryEvent};
#[cfg(feature = "pdf")]
#[cfg_attr(docsrs, doc(cfg(feature = "pdf")))]
pub use self::pdf::{Letterhead, Logo};
pub use self::record::{DocumentCertificate, DocumentRecord, PolicyRecord};
pub use self::status::{CertificateApproval, CertificateStatus};
