//! Modality-generic dispatch machinery for
//! [`elide_runtime_governance::policy::Policy`] compilation.
//!
//! Two modules:
//!
//! - [`dispatch`]: the modality-generic outer loop that walks
//!   `&[Policy]` in precedence order, per-rule dispatches through
//!   a caller-supplied bridge callback. Defines the [`Target`]
//!   enum (rule / fallback / override) that per-modality entries
//!   attach their built operator onto.
//! - [`selector`]: attribution builders (per-rule, per-fallback,
//!   per-override) plus the predicate compiler that maps a wire
//!   [`Predicate`] to an elide selector.
//!
//! Nothing modality-specific lives here. The per-modality entry
//! files ([`super::text`] etc.) pass their [`operator`]
//! builders in as callbacks.
//!
//! [`dispatch`]: super::dispatch
//! [`operator`]: super::operator
//! [`Predicate`]: elide_runtime_governance::policy::Predicate
//! [`selector`]: super::selector

pub(in crate::redact) use super::dispatch::{Target, attach_policies};
