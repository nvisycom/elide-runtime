//! A certificate's [`CertificateStatus`], from the host's
//! [`CertificateApproval`] and what the certificate left visible.

use elide::certificate::Disclosure;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::DocumentCertificate;

/// Where a release stands in the host's review, as the host knows it.
///
/// Approval happens after the redaction runs, and the certificate is
/// sealed when it is issued, so it is the host's to say, not the
/// certificate's. It carries no data of its own: who approved, and
/// when, is the host's own event in the
/// [activity](DocumentCertificate::activity), so the two cannot
/// disagree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CertificateApproval {
    /// The host does not track approval for this release.
    #[default]
    Untracked,
    /// A review is open, or the host requires one, and no one has
    /// approved yet.
    Pending,
    /// A reviewer signed off on this redaction's output.
    Approved,
    /// A later redaction of the same document was approved in its
    /// place.
    Superseded,
}

/// The one status a certificate shows its reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CertificateStatus {
    /// The release is final: approved, or nothing in it is left for a
    /// person to check.
    Complete,
    /// A person must still look at the release before it is final.
    ///
    /// Either a sign-off is pending, or, with no review, a finding was
    /// left visible because no rule matched it.
    NeedsReview,
    /// A later approved redaction of the same document replaced this
    /// one.
    Superseded,
}

impl DocumentCertificate {
    /// The status the certificate shows under the host's `approval`.
    ///
    /// The host's word wins: superseded, then approved, which is
    /// complete even with an unmatched finding visible, since the
    /// reviewer approved the output with it in view. A pending
    /// review needs review. With no review, a finding left visible
    /// because no rule matched it needs review, and anything else is
    /// complete.
    #[must_use]
    pub fn status(&self, approval: CertificateApproval) -> CertificateStatus {
        match approval {
            CertificateApproval::Superseded => CertificateStatus::Superseded,
            CertificateApproval::Approved => CertificateStatus::Complete,
            CertificateApproval::Pending => CertificateStatus::NeedsReview,
            CertificateApproval::Untracked if self.has_unmatched() => {
                CertificateStatus::NeedsReview
            }
            CertificateApproval::Untracked => CertificateStatus::Complete,
        }
    }

    /// Whether a finding was left visible because no rule matched it.
    fn has_unmatched(&self) -> bool {
        self.redaction
            .disclosed
            .iter()
            .any(|item| matches!(item.why, Disclosure::Unmatched))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{certificate, every_section};

    #[test]
    fn the_host_s_word_comes_first() {
        // `every_section` leaves an unmatched finding visible.
        let unmatched = every_section();
        assert_eq!(
            unmatched.status(CertificateApproval::Superseded),
            CertificateStatus::Superseded
        );
        assert_eq!(
            unmatched.status(CertificateApproval::Approved),
            CertificateStatus::Complete
        );
        assert_eq!(
            unmatched.status(CertificateApproval::Pending),
            CertificateStatus::NeedsReview
        );
        assert_eq!(
            unmatched.status(CertificateApproval::Untracked),
            CertificateStatus::NeedsReview
        );
    }

    #[test]
    fn with_no_review_only_an_unmatched_finding_needs_one() {
        let clean = certificate(3);
        assert_eq!(
            clean.status(CertificateApproval::Untracked),
            CertificateStatus::Complete
        );
        assert_eq!(
            clean.status(CertificateApproval::Pending),
            CertificateStatus::NeedsReview
        );
    }
}
