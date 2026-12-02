#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![doc = include_str!("../README.md")]

//! What a deployment decides once, before any request arrives.
//!
//! A [`Deployment`] is the whole of it: which backends exist and
//! how to reach them, which of them a caller may select, and the
//! codec and enrichment knobs that apply to every document. It is
//! plain serde, so a host either deserializes one — from TOML, or
//! any format of its own — or builds one in code with
//! [`Deployment::builder`]. Both produce the same value.
//!
//! Two TOML loaders, both validated: [`from_toml`] expands `${VAR}`
//! from the environment, and [`from_toml_resolved`] from somewhere
//! else — a vault, a secret store, a test. Reading the document from
//! a file, a database row, or a config map is the host's own step;
//! every failure is an elide [`Configuration`] error.
//!
//! [`from_toml`]: Deployment::from_toml
//! [`from_toml_resolved`]: Deployment::from_toml_resolved
//! [`Configuration`]: elide::ErrorKind::Configuration
//!
//! This is deliberately *not* request schema. Everything here is
//! owned by whoever operates the deployment: it carries API keys
//! and base URLs, and a request never sends any of it. What a
//! request may say is in `elide-runtime-governance` (the policies and
//! vocabulary) and `elide-runtime-provider` (the per-request context).
//!
//! ## What a host writes
//!
//! ```
//! use elide_runtime_deployment::Deployment;
//!
//! // From a file the host has read; `${VAR}` is expanded from the
//! // environment.
//! let deployment = Deployment::from_toml(r#"
//!     [[recognizers.ner]]
//!     name = "medical-ner"
//!     tags = ["medical"]
//!     kind = "bento"
//!     base_url = "https://ner.internal"
//!     model = "clinical"
//! "#).expect("a valid deployment");
//!
//! assert_eq!(deployment.recognizers().ner.len(), 1);
//! ```
//!
//! The same thing in code, lowering into the identical value:
//!
//! ```
//! use elide_runtime_deployment::Deployment;
//! use elide_runtime_deployment::component::NerBackend;
//!
//! let deployment = Deployment::builder()
//!     .ner("medical-ner", NerBackend::bento("https://ner.internal", "clinical"))
//!     .tags(["medical"])
//!     .finish()
//!     .build()?;
//! # Ok::<_, elide::Error>(())
//! ```

mod builder;
mod deployment;
mod feature;
mod load;

pub mod component;

pub use self::builder::{ComponentEntry, DeploymentBuilder};
pub use self::deployment::Deployment;
pub use self::feature::{Lingua, RateLimit};
