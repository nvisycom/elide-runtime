//! A [`Certificate`] rendered as a PDF/A-2b document, typeset with
//! Typst.
//!
//! The layout is `certificate.typ`, compiled in with the fonts it sets, Inter
//! and JetBrains Mono, which cover Latin, Greek, Cyrillic, and Vietnamese. The
//! `noto` feature adds Noto Sans for Chinese, Japanese, Korean, Arabic, Hebrew,
//! Devanagari, Bengali, Tamil, Thai, Armenian, and Georgian, which Typst falls
//! back to for any character the first two lack. Everything the page shows is
//! worded and formatted here and handed over as JSON, so the template only lays
//! out, and no value a caller or a document supplied is ever read as markup.
//!
//! The page summarizes: findings are counted by label, not listed one by one. A
//! reader who needs each finding follows the letterhead's verification link,
//! drawn as a QR code.
//!
//! What only the host knows, such as who uploaded the document, its id for the
//! certificate, and the host's name and logo, arrives on a [`Letterhead`].

use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;
use std::sync::LazyLock;

use elide::audit::redaction::Selected;
use elide::content::ContentClass;
use elide::entity::LabelRef;
use elide::redaction::Attribution;
use elide::{Error, ErrorKind, Result};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use qrcode::render::svg;
use qrcode::{EcLevel, QrCode};
use serde::Serialize;
use typst::diag::{FileError, FileResult, SourceDiagnostic};
use typst::foundations::{Bytes, Datetime, Duration, Smart};
use typst::syntax::{FileId, RootedPath, Source, VirtualPath, VirtualRoot};
use typst::text::{Font, FontBook};
use typst::utils::LazyHash;
use typst::{Library, LibraryExt, World};
use typst_layout::PagedDocument;
use typst_pdf::{PdfOptions, PdfStandard, PdfStandards};

use crate::{
    Certificate, CertificateActivityKind, CertificateApproval, CertificateStatus, Disclosure,
    HistoryEvent,
};

/// The template, compiled in.
const TEMPLATE: &str = include_str!("certificate.typ");

/// The fonts the template sets, compiled in: Inter for text and JetBrains Mono
/// for digests, both under the SIL Open Font License
/// (`assets/fonts/*-LICENSE.txt`).
const FONT_FILES: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
];

/// The fallbacks for scripts the template's fonts lack, compiled in with the
/// `noto` feature: Noto Sans, under the SIL Open Font License
/// (`assets/fonts/noto/*-LICENSE.txt`). The CJK collection is most of the
/// weight, so it stays opt-in.
#[cfg(feature = "noto")]
const NOTO_FILES: &[&[u8]] = &[
    include_bytes!("../assets/fonts/noto/NotoSansCJK-Regular.ttc"),
    include_bytes!("../assets/fonts/noto/NotoSansArabic-Regular.ttf"),
    include_bytes!("../assets/fonts/noto/NotoSansHebrew-Regular.ttf"),
    include_bytes!("../assets/fonts/noto/NotoSansDevanagari-Regular.ttf"),
    include_bytes!("../assets/fonts/noto/NotoSansBengali-Regular.ttf"),
    include_bytes!("../assets/fonts/noto/NotoSansTamil-Regular.ttf"),
    include_bytes!("../assets/fonts/noto/NotoSansThai-Regular.ttf"),
    include_bytes!("../assets/fonts/noto/NotoSansArmenian-Regular.ttf"),
    include_bytes!("../assets/fonts/noto/NotoSansGeorgian-Regular.ttf"),
];
#[cfg(not(feature = "noto"))]
const NOTO_FILES: &[&[u8]] = &[];

/// The elide mark, the default logo.
const ELIDE_MARK: &[u8] = include_bytes!("../assets/logo.svg");

/// The ink of the QR code: the page's text color.
const QR_INK: &str = "#282a30";

/// What the host adds to a certificate's page, beside what elide recorded.
///
/// The host gives its own name and logo, the certificate's id, and where to
/// verify it.
#[derive(Debug, Clone)]
pub struct Letterhead {
    /// Who issues the certificate, such as `nvisy.com`.
    ///
    /// It is named at the top of the page, in its footer, and in its PDF
    /// metadata.
    pub issuer: String,
    /// The issuer's logo, drawn beside its name.
    ///
    /// It is the elide mark unless the host gives its own, and none when set to
    /// `None`.
    pub logo: Option<Logo>,
    /// The certificate's id in the issuer's records, such as `CERT-01A2318A`.
    pub reference: Option<String>,
    /// Where a reader checks the certificate and sees each finding.
    ///
    /// It is drawn as a QR code beside the file name and linked above the
    /// findings.
    pub verify_url: Option<String>,
    /// The zone every time on the page is shown in.
    pub timezone: TimeZone,
    /// Display names, by the account id the certificate and history use.
    ///
    /// They name who redacted the file, each reviewer, and each host event's
    /// actor. An id with no name here prints as it is.
    pub names: HashMap<String, String>,
    /// Where the release stands in the host's review, which the page's [status]
    /// follows.
    ///
    /// [status]: Certificate::status
    pub approval: CertificateApproval,
}

impl Letterhead {
    /// A letterhead for `issuer`, with the elide mark and nothing else set.
    ///
    /// It has no reference, no verification link, no display names, times in
    /// UTC, and no review of the host's.
    pub fn new(issuer: impl Into<String>) -> Self {
        Self {
            issuer: issuer.into(),
            logo: Some(Logo::elide()),
            reference: None,
            verify_url: None,
            timezone: TimeZone::UTC,
            names: HashMap::new(),
            approval: CertificateApproval::default(),
        }
    }

    /// The letterhead with `logo` beside the issuer's name.
    #[must_use]
    pub fn with_logo(mut self, logo: Logo) -> Self {
        self.logo = Some(logo);
        self
    }

    /// The letterhead with no logo: the issuer's name alone.
    #[must_use]
    pub fn without_logo(mut self) -> Self {
        self.logo = None;
        self
    }

    /// The letterhead naming the certificate by `reference`.
    #[must_use]
    pub fn with_reference(mut self, reference: impl Into<String>) -> Self {
        self.reference = Some(reference.into());
        self
    }

    /// The letterhead pointing readers to `url` to verify the certificate.
    #[must_use]
    pub fn with_verify_url(mut self, url: impl Into<String>) -> Self {
        self.verify_url = Some(url.into());
        self
    }

    /// The letterhead for a release standing at `approval` in the host's
    /// review.
    #[must_use]
    pub fn with_approval(mut self, approval: CertificateApproval) -> Self {
        self.approval = approval;
        self
    }

    /// The letterhead showing times in `timezone`.
    #[must_use]
    pub fn with_timezone(mut self, timezone: TimeZone) -> Self {
        self.timezone = timezone;
        self
    }

    /// The letterhead printing `account` as `name`.
    #[must_use]
    pub fn with_name(mut self, account: impl Into<String>, name: impl Into<String>) -> Self {
        self.names.insert(account.into(), name.into());
        self
    }

    /// The letterhead printing each account in `names` as its name: each pair
    /// as [`with_name`] takes them.
    ///
    /// [`with_name`]: Self::with_name
    #[must_use]
    pub fn with_names(
        mut self,
        names: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
    ) -> Self {
        self.names.extend(
            names
                .into_iter()
                .map(|(account, name)| (account.into(), name.into())),
        );
        self
    }

    /// The name `id` prints as: its display name, or the id itself.
    fn name<'a>(&'a self, id: &'a str) -> &'a str {
        self.names.get(id).map_or(id, String::as_str)
    }
}

/// An issuer's logo for the certificate's page, as SVG or PNG image bytes.
///
/// The bytes are shared, not copied, into each render, so one logo can back
/// every certificate a host issues.
#[derive(Debug, Clone)]
pub enum Logo {
    /// An SVG image.
    Svg(bytes::Bytes),
    /// A PNG image.
    Png(bytes::Bytes),
}

impl Logo {
    /// The elide mark, the logo a letterhead carries by default.
    #[must_use]
    pub fn elide() -> Self {
        Self::Svg(bytes::Bytes::from_static(ELIDE_MARK))
    }

    /// The path the template reads it from, whose extension tells Typst the
    /// format.
    const fn path(&self) -> &'static str {
        match self {
            Self::Svg(_) => "/logo.svg",
            Self::Png(_) => "/logo.png",
        }
    }

    fn bytes(&self) -> &bytes::Bytes {
        match self {
            Self::Svg(bytes) | Self::Png(bytes) => bytes,
        }
    }
}

impl Certificate {
    /// The certificate as a PDF/A-2b document, on `letterhead`.
    ///
    /// Its [activity] includes the host's `history`, each action printed by its
    /// [`Display`] after its actor's name: "uploaded the file".
    ///
    /// The same certificate on the same letterhead, with the same history,
    /// renders the same bytes: the PDF is dated when the certificate was
    /// issued, not when it was rendered.
    ///
    /// # Errors
    ///
    /// Returns [`MalformedInput`] for a verification link too long for a QR
    /// code, and [`Processing`] if the page cannot be typeset, such as for a
    /// logo that is not a valid image of its kind.
    ///
    /// [activity]: Self::activity
    /// [`MalformedInput`]: ErrorKind::MalformedInput
    /// [`Processing`]: ErrorKind::Processing
    pub fn to_pdf<A: Clone + Display>(
        &self,
        letterhead: &Letterhead,
        history: &[HistoryEvent<A>],
    ) -> Result<Vec<u8>> {
        let document = self.typeset(letterhead, history)?;
        let options = PdfOptions {
            ident: Smart::Custom(self.report.id.to_string()),
            creator: Smart::Custom(Some(format!("elide-runtime {}", env!("CARGO_PKG_VERSION")))),
            timestamp: Some(typst_pdf::Timestamp::new_utc(datetime(self.issued_at))),
            standards: PdfStandards::new(&[PdfStandard::A_2b])
                .map_err(|err| failed(err.message().as_str()))?,
            ..PdfOptions::default()
        };
        typst_pdf::pdf(&document, &options).map_err(|errors| diagnostics(&errors))
    }

    /// The certificate laid out as pages.
    fn typeset<A: Clone + Display>(
        &self,
        letterhead: &Letterhead,
        history: &[HistoryEvent<A>],
    ) -> Result<PagedDocument> {
        let qr = letterhead.verify_url.as_deref().map(qr_code).transpose()?;
        let view = View::new(self, letterhead, history, qr.is_some());
        let data = serde_json::to_vec(&view).map_err(|err| failed(&err.to_string()))?;
        let world = Page::new(data, letterhead.logo.as_ref(), qr);
        typst::compile(&world)
            .output
            .map_err(|errors| diagnostics(&errors))
    }
}

/// `url` as a QR code, drawn as SVG in the page's ink, without the quiet zone:
/// the page's margin is one.
fn qr_code(url: &str) -> Result<String> {
    let code = QrCode::with_error_correction_level(url, EcLevel::M).map_err(|err| {
        Error::new(
            ErrorKind::MalformedInput,
            format!("the verification link cannot be drawn as a QR code: {err}"),
        )
    })?;
    Ok(code
        .render::<svg::Color<'_>>()
        .quiet_zone(false)
        .dark_color(svg::Color(QR_INK))
        .light_color(svg::Color("#ffffff"))
        .build())
}

/// What the template shows, worded and formatted.
#[derive(Serialize)]
struct View {
    /// The PDF's title.
    title: String,
    issuer: String,
    logo: Option<&'static str>,
    reference: Option<String>,
    /// The file the certificate covers, as the page's heading.
    file: String,
    /// Whether a QR code is drawn beside the heading.
    qr: bool,
    verify: Option<Link>,
    /// The certificate's status under the letterhead's approval.
    status: CertificateStatus,
    /// Beside the status: when, by whom, and under which policies.
    facts: Vec<Fact>,
    /// The original file's sealed digest, then the redacted file's.
    hashes: Vec<Fact>,
    activity: Vec<Event>,
    withheld: Group,
    visible: Group,
    /// The hidden content removed, by class.
    removed: Group,
    /// The hidden content kept, by class.
    kept: Group,
    /// Which zone the page's times are in.
    zone: String,
    /// The applied report's digest, the record the certificate was read from:
    /// elide's BLAKE3 audit hash, unlike the files' SHA-256, so the page names
    /// each algorithm where it applies.
    record: String,
}

#[derive(Serialize)]
struct Link {
    url: String,
    /// The link as printed: without its scheme.
    text: String,
}

#[derive(Serialize)]
struct Fact {
    label: &'static str,
    value: String,
}

/// One row of the activity: "`who` `what`", dated.
#[derive(Serialize)]
struct Event {
    #[serde(skip)]
    at: Timestamp,
    /// The date, on the first event of each day only.
    day: String,
    time: String,
    who: String,
    what: String,
}

/// The findings withheld or left visible, counted by label, or the hidden
/// content removed or kept, counted by class.
#[derive(Serialize)]
struct Group {
    total: usize,
    rows: Vec<Row>,
}

#[derive(Serialize)]
struct Row {
    label: String,
    count: usize,
    /// For a withheld label, the rule that withheld it; for removed hidden
    /// content, how it went; for anything visible, why.
    note: String,
    /// Visible because no rule matched: the row a reader must not miss.
    flag: bool,
}

impl View {
    fn new<A: Clone + Display>(
        certificate: &Certificate,
        letterhead: &Letterhead,
        history: &[HistoryEvent<A>],
        qr: bool,
    ) -> Self {
        let zone = &letterhead.timezone;
        let withheld = withheld(certificate);
        let visible = visible(certificate);

        let policies: Vec<&str> = certificate
            .policies
            .iter()
            .map(|policy| policy.name.as_str())
            .collect();
        let facts = vec![
            Fact {
                label: "Issued",
                value: format!(
                    "{}, {}",
                    zoned(certificate.issued_at, zone, "%-d %b %Y"),
                    zoned(certificate.issued_at, zone, "%H:%M"),
                ),
            },
            Fact {
                label: "Redacted by",
                value: letterhead.name(&certificate.redacted_by).to_owned(),
            },
            Fact {
                label: if policies.len() > 1 {
                    "Policies"
                } else {
                    "Policy"
                },
                value: if policies.is_empty() {
                    "—".to_owned()
                } else {
                    policies.join(", ")
                },
            },
        ];

        Self {
            title: format!("Redaction certificate for {}", certificate.document.name),
            issuer: letterhead.issuer.clone(),
            logo: letterhead.logo.as_ref().map(Logo::path),
            reference: letterhead.reference.clone(),
            file: certificate.document.name.to_string(),
            qr,
            verify: letterhead.verify_url.as_ref().map(|url| Link {
                url: url.clone(),
                text: url
                    .trim_start_matches("https://")
                    .trim_start_matches("http://")
                    .to_owned(),
            }),
            status: certificate.status(letterhead.approval),
            facts,
            hashes: vec![
                Fact {
                    label: "Original file (sealed)",
                    value: certificate.document.sealed.to_string(),
                },
                Fact {
                    label: "Redacted file",
                    value: certificate.document.output.to_string(),
                },
            ],
            activity: activity(certificate, letterhead, history),
            withheld,
            visible,
            removed: removed(certificate),
            kept: kept(certificate),
            zone: zone_note(certificate.issued_at, zone),
            record: certificate.report.digest.to_string(),
        }
    }
}

impl Group {
    /// The rows, most frequent label first; flagged rows lead.
    fn new(mut rows: Vec<Row>) -> Self {
        rows.sort_by(|a, b| {
            b.flag
                .cmp(&a.flag)
                .then(b.count.cmp(&a.count))
                .then_with(|| a.label.cmp(&b.label))
        });
        Self {
            total: rows.iter().map(|row| row.count).sum(),
            rows,
        }
    }
}

/// The withheld findings detection or review made, by label, each with the
/// rule that withheld it, and a
/// count of any others.
///
/// Counted by [`Certificate::withheld_by_label`], so the page and a
/// host's own count agree.
fn withheld(certificate: &Certificate) -> Group {
    let mut rules: BTreeMap<&LabelRef, Vec<String>> = BTreeMap::new();
    for item in certificate
        .withheld
        .iter()
        .filter(|item| item.finding.class.is_none())
    {
        let rules = rules.entry(&item.finding.label).or_default();
        let rule = rule(&item.selection);
        if !rule.is_empty() && !rules.contains(&rule) {
            rules.push(rule);
        }
    }
    Group::new(
        certificate
            .withheld_by_label()
            .into_iter()
            .map(|(name, count)| Row {
                label: certificate.label_name(name).to_owned(),
                count,
                note: match rules.get(name).map_or(&[][..], Vec::as_slice) {
                    [] => String::new(),
                    [rule] => rule.clone(),
                    [rule, others @ ..] => format!("{rule} + {} more", others.len()),
                },
                flag: false,
            })
            .collect(),
    )
}

/// The visible findings detection or review made, by label, with why.
fn visible(certificate: &Certificate) -> Group {
    disclosed(
        &FINDINGS,
        certificate
            .disclosed
            .iter()
            .filter(|item| item.finding.class.is_none())
            .map(|item| {
                (
                    certificate.label_name(&item.finding.label).to_owned(),
                    &item.why,
                )
            }),
    )
}

/// The hidden content kept, by class, with why.
fn kept(certificate: &Certificate) -> Group {
    disclosed(
        &HIDDEN,
        certificate.disclosed.iter().filter_map(|item| {
            let class = item.finding.class?;
            Some((noun(class).to_owned(), &item.why))
        }),
    )
}

/// The hidden content removed, by class: stripped as the document was read,
/// redacted once flagged, or both.
///
/// Counted by [`Certificate::hidden_by_class`], so the page and a host's own
/// count agree.
fn removed(certificate: &Certificate) -> Group {
    Group::new(
        certificate
            .hidden_by_class()
            .into_iter()
            .filter(|(_, count)| count.removed() > 0)
            .map(|(class, count)| Row {
                label: noun(class).to_owned(),
                count: count.removed(),
                note: match (count.stripped, count.redacted) {
                    (_, 0) => "Stripped".to_owned(),
                    (0, _) => "Redacted".to_owned(),
                    (stripped, redacted) => format!("{stripped} stripped · {redacted} redacted"),
                },
                flag: false,
            })
            .collect(),
    )
}

/// How a group words why `n` items are visible.
struct Reasons {
    /// A reviewer suppressed them.
    suppressed: fn(usize) -> String,
    /// A rule kept them.
    kept: fn(usize) -> String,
}

/// Findings: a reviewer suppresses a false positive, and a policy keeps one.
const FINDINGS: Reasons = Reasons {
    suppressed: |n| count(n, "false positive"),
    kept: |n| format!("{n} kept by policy"),
};

/// Hidden content: a reviewer's keep suppresses the item, and the runtime keeps
/// whatever nothing marked for removal.
const HIDDEN: Reasons = Reasons {
    suppressed: |n| format!("{n} kept in review"),
    kept: |n| format!("{n} not marked for removal"),
};

/// `items`, each named and with why it is visible, by name: those no rule
/// matched apart, flagged, and the rest by the decision that kept them, worded
/// by `reasons`.
fn disclosed<'a>(
    reasons: &Reasons,
    items: impl Iterator<Item = (String, &'a Disclosure)>,
) -> Group {
    #[derive(Default)]
    struct Why {
        suppressed: usize,
        kept: usize,
        unmatched: usize,
    }
    let mut labels: BTreeMap<String, Why> = BTreeMap::new();
    for (name, disclosure) in items {
        let why = labels.entry(name).or_default();
        match disclosure {
            Disclosure::Suppressed => why.suppressed += 1,
            Disclosure::Kept { .. } => why.kept += 1,
            Disclosure::Unchosen => why.unmatched += 1,
        }
    }
    let mut rows = Vec::new();
    for (label, why) in labels {
        if why.unmatched > 0 {
            rows.push(Row {
                label: label.clone(),
                count: why.unmatched,
                note: "No rule matched".to_owned(),
                flag: true,
            });
        }
        if why.suppressed + why.kept > 0 {
            let mut note = Vec::new();
            if why.suppressed > 0 {
                note.push((reasons.suppressed)(why.suppressed));
            }
            if why.kept > 0 {
                note.push((reasons.kept)(why.kept));
            }
            rows.push(Row {
                label,
                count: why.suppressed + why.kept,
                note: note.join(" · "),
                flag: false,
            });
        }
    }
    Group::new(rows)
}

/// The certificate's [activity], in words, each account by its letterhead name
/// and each day's date on its first event.
///
/// [activity]: Certificate::activity
fn activity<A: Clone + Display>(
    certificate: &Certificate,
    letterhead: &Letterhead,
    history: &[HistoryEvent<A>],
) -> Vec<Event> {
    let zone = &letterhead.timezone;
    let mut events: Vec<Event> = certificate
        .activity(history)
        .into_iter()
        .map(|entry| Event {
            at: entry.at,
            day: String::new(),
            time: zoned(entry.at, zone, "%H:%M"),
            who: letterhead.name(&entry.by).to_owned(),
            what: match entry.kind {
                CertificateActivityKind::Host { action } => action.to_string(),
                CertificateActivityKind::Reviewed { findings, hidden } => {
                    format!("reviewed {}", items(findings, hidden))
                }
                CertificateActivityKind::Redacted {
                    findings: 0,
                    hidden: 0,
                } => "redacted the file".to_owned(),
                CertificateActivityKind::Redacted { findings, hidden } => {
                    format!("redacted {}", items(findings, hidden))
                }
            },
        })
        .collect();

    // The year only where it is not the year the certificate was
    // issued, which its header gives.
    let year = zoned(certificate.issued_at, zone, "%Y");
    let mut last = String::new();
    for event in &mut events {
        let day = if zoned(event.at, zone, "%Y") == year {
            zoned(event.at, zone, "%-d %b")
        } else {
            zoned(event.at, zone, "%-d %b %Y")
        };
        if day != last {
            event.day.clone_from(&day);
            last = day;
        }
    }
    events
}

/// One item of `class`, in English: `tracked change` for
/// [`ContentClass::Revision`].
const fn noun(class: ContentClass) -> &'static str {
    match class {
        ContentClass::Body => "body content",
        ContentClass::AltText => "alternative text",
        ContentClass::Properties => "document property",
        ContentClass::CustomData => "custom data",
        ContentClass::Transport => "transport header",
        ContentClass::ApplicationData => "application data",
        ContentClass::Printer => "printer setting",
        ContentClass::FormField => "form field",
        ContentClass::Navigation => "bookmark",
        ContentClass::Comment => "comment",
        ContentClass::Revision => "tracked change",
        ContentClass::Annotation => "annotation",
        ContentClass::PriorVersion => "prior version",
        ContentClass::Undisplayed => "undisplayed element",
        ContentClass::Thumbnail => "thumbnail",
        ContentClass::Link => "external link",
        ContentClass::DataConnection => "data connection",
        ContentClass::Script => "script",
        ContentClass::Macro => "macro",
        ContentClass::Action => "action",
        ContentClass::Control => "control",
        ContentClass::AddIn => "add-in",
        ContentClass::Identifier => "identifier",
        ContentClass::FilePath => "file path",
        ContentClass::Signature => "signature",
        ContentClass::Credential => "credential",
        ContentClass::Unreadable => "unreadable embedded file",
    }
}

/// Why the rule that hid a finding fired: its citation, or its name.
fn rule(selection: &Selected) -> String {
    match &selection.attribution {
        Some(Attribution::Cited(cited)) => format!("{} {}", cited.authority, cited.citation),
        Some(Attribution::Freeform(freeform)) => freeform.name.to_string(),
        None => String::new(),
    }
}

/// `findings` and `hidden` items in words, leaving out a count of none: "3
/// findings and 1 hidden item".
fn items(findings: usize, hidden: usize) -> String {
    match (findings, hidden) {
        (_, 0) => count(findings, "finding"),
        (0, _) => count(hidden, "hidden item"),
        _ => format!(
            "{} and {}",
            count(findings, "finding"),
            count(hidden, "hidden item")
        ),
    }
}

fn count(n: usize, noun: &str) -> String {
    if n == 1 {
        format!("1 {noun}")
    } else {
        format!("{n} {noun}s")
    }
}

/// `at` in `zone`, formatted by `format`.
fn zoned(at: Timestamp, zone: &TimeZone, format: &str) -> String {
    at.to_zoned_datetime(zone.clone())
        .strftime(format)
        .to_string()
}

/// Which zone the page's times are in, with its offset when the certificate was
/// issued.
fn zone_note(at: Timestamp, zone: &TimeZone) -> String {
    let offset = zoned(at, zone, "%:z");
    match zone.iana_name() {
        Some("UTC") | None if offset == "+00:00" => "Times in UTC".to_owned(),
        Some(name) => format!("Times in {name} (UTC{offset})"),
        // A fixed offset, or a zone read from a POSIX `TZ` string:
        // no name to give, so the offset is the zone.
        None => format!("Times in UTC{offset}"),
    }
}

/// `at` as Typst's datetime, in UTC.
fn datetime(at: Timestamp) -> Datetime {
    let utc = at.to_zoned_datetime(TimeZone::UTC);
    // A timestamp jiff holds is always a valid date and time.
    Datetime::from_ymd_hms(
        i32::from(utc.year()),
        u8::try_from(utc.month()).unwrap_or(1),
        u8::try_from(utc.day()).unwrap_or(1),
        u8::try_from(utc.hour()).unwrap_or(0),
        u8::try_from(utc.minute()).unwrap_or(0),
        u8::try_from(utc.second()).unwrap_or(0),
    )
    .unwrap_or_else(|| Datetime::from_ymd(1970, 1, 1).expect("the epoch is a date"))
}

fn failed(message: &str) -> Error {
    Error::new(
        ErrorKind::Processing,
        format!("the certificate could not be rendered: {message}"),
    )
}

fn diagnostics(errors: &[SourceDiagnostic]) -> Error {
    let messages: Vec<&str> = errors.iter().map(|error| error.message.as_str()).collect();
    failed(&messages.join("; "))
}

/// The template's fonts and any fallbacks, loaded once. A collection file
/// yields each of its faces.
static FONTS: LazyLock<(LazyHash<FontBook>, Vec<Font>)> = LazyLock::new(|| {
    let fonts: Vec<Font> = FONT_FILES
        .iter()
        .chain(NOTO_FILES)
        .flat_map(|data| Font::iter(Bytes::new(*data)))
        .collect();
    (LazyHash::new(FontBook::from_fonts(&fonts)), fonts)
});

/// Typst's standard library, built once.
static LIBRARY: LazyLock<LazyHash<Library>> =
    LazyLock::new(|| LazyHash::new(Library::builder().build()));

/// The world one certificate is typeset in: the template, its data, the logo,
/// and the QR code, and nothing else. It reads no file system and no clock.
struct Page {
    main: Source,
    data: Bytes,
    logo: Option<(FileId, Bytes)>,
    qr: Option<Bytes>,
}

impl Page {
    fn new(data: Vec<u8>, logo: Option<&Logo>, qr: Option<String>) -> Self {
        Self {
            main: Source::new(file("/certificate.typ"), TEMPLATE.to_owned()),
            data: Bytes::new(data),
            logo: logo.map(|logo| (file(logo.path()), Bytes::new(logo.bytes().clone()))),
            qr: qr.map(|svg| Bytes::new(svg.into_bytes())),
        }
    }
}

/// The id of `path` in the page's project.
fn file(path: &str) -> FileId {
    let path = VirtualPath::new(path).expect("the page's paths are fixed and valid");
    FileId::new(RootedPath::new(VirtualRoot::Project, path))
}

impl World for Page {
    fn library(&self) -> &LazyHash<Library> {
        &LIBRARY
    }

    fn book(&self) -> &LazyHash<FontBook> {
        &FONTS.0
    }

    fn main(&self) -> FileId {
        self.main.id()
    }

    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main.id() {
            Ok(self.main.clone())
        } else {
            Err(FileError::AccessDenied)
        }
    }

    fn file(&self, id: FileId) -> FileResult<Bytes> {
        if id == file("/certificate.json") {
            return Ok(self.data.clone());
        }
        if let Some(qr) = &self.qr
            && id == file("/qr.svg")
        {
            return Ok(qr.clone());
        }
        match &self.logo {
            Some((logo, bytes)) if *logo == id => Ok(bytes.clone()),
            _ => Err(FileError::AccessDenied),
        }
    }

    fn font(&self, index: usize) -> Option<Font> {
        FONTS.1.get(index).cloned()
    }

    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture::{certificate, every_section};

    /// No host history.
    const NONE: &[HistoryEvent] = &[];

    /// The letterhead a host would add: its name, the certificate's id and
    /// where to verify it.
    fn letterhead() -> Letterhead {
        Letterhead::new("nvisy.com")
            .with_reference("CERT-01A2318A")
            .with_verify_url("https://nvisy.com/verify/CERT-01A2318A")
    }

    /// An upload the host saw the day before.
    fn history() -> [HistoryEvent; 1] {
        [HistoryEvent::new(
            "2026-11-30T16:20:00Z".parse().unwrap(),
            "ada@example.com",
            "uploaded the file".to_owned(),
        )]
    }

    #[test]
    fn every_section_typesets() {
        let full = every_section();
        full.typeset(&letterhead(), &history())
            .expect("every section typesets");

        let view = View::new(&full, &letterhead(), &history(), true);
        let activity: Vec<(&str, &str, &str, &str)> = view
            .activity
            .iter()
            .map(|e| {
                (
                    e.day.as_str(),
                    e.time.as_str(),
                    e.who.as_str(),
                    e.what.as_str(),
                )
            })
            .collect();
        assert_eq!(
            activity,
            [
                ("30 Nov", "16:20", "ada@example.com", "uploaded the file"),
                ("1 Dec", "09:05", "ada@example.com", "reviewed 2 findings"),
                ("", "09:30", "grace@example.com", "reviewed 1 hidden item"),
                (
                    "",
                    "10:40",
                    "redactor@example.com",
                    "redacted 3 findings and 1 hidden item"
                ),
            ],
            "the host's events, each reviewer once, and the redaction when it \
             ran, in order, each day dated once",
        );
        assert_eq!(
            view.status,
            CertificateStatus::NeedsReview,
            "a finding no rule matched is still visible, so the status flags it",
        );

        let rows = |group: &Group| -> Vec<(String, usize, String, bool)> {
            group
                .rows
                .iter()
                .map(|r| (r.label.clone(), r.count, r.note.clone(), r.flag))
                .collect()
        };
        let cited = "45 CFR §164.514(b)(2)(i)(F)".to_owned();
        assert_eq!(
            rows(&view.withheld),
            [
                ("email address".to_owned(), 2, cited.clone(), false),
                ("person name".to_owned(), 1, cited, false),
            ],
            "withheld findings counted by label, the most frequent first",
        );
        assert_eq!(
            rows(&view.visible),
            [
                (
                    "employee_id".to_owned(),
                    1,
                    "No rule matched".to_owned(),
                    true
                ),
                (
                    "person name".to_owned(),
                    2,
                    "1 false positive · 1 kept by policy".to_owned(),
                    false,
                ),
            ],
            "the unmatched finding leads, flagged and named by its id, which no \
             catalog named; the rest say why",
        );
        assert_eq!(view.visible.total, 3);
        assert_eq!(
            rows(&view.removed),
            [
                (
                    "comment".to_owned(),
                    4,
                    "3 stripped · 1 redacted".to_owned(),
                    false,
                ),
                (
                    "document property".to_owned(),
                    1,
                    "Stripped".to_owned(),
                    false
                ),
            ],
            "hidden content removed by class, stripped and redacted together",
        );
        assert_eq!(
            rows(&view.kept),
            [(
                "document property".to_owned(),
                2,
                "1 kept in review · 1 not marked for removal".to_owned(),
                false,
            )],
            "hidden content kept by class, with why, apart from the findings",
        );
        assert_eq!(
            view.verify.as_ref().map(|link| link.text.as_str()),
            Some("nvisy.com/verify/CERT-01A2318A"),
        );
    }

    #[test]
    fn the_page_counts_as_the_certificate_does() {
        let full = every_section();
        let view = View::new(&full, &letterhead(), &history(), false);
        let page = |group: &Group| -> BTreeMap<String, usize> {
            let mut counts = BTreeMap::new();
            for row in &group.rows {
                *counts.entry(row.label.clone()).or_default() += row.count;
            }
            counts
        };
        let spelled = |counts: BTreeMap<&LabelRef, usize>| -> BTreeMap<String, usize> {
            counts
                .into_iter()
                .map(|(name, count)| (full.label_name(name).to_owned(), count))
                .collect()
        };
        assert_eq!(page(&view.withheld), spelled(full.withheld_by_label()));
        assert_eq!(page(&view.visible), spelled(full.disclosed_by_label()));
        let (employee, person) = (LabelRef::from("employee_id"), LabelRef::from("person_name"));
        assert_eq!(
            full.disclosed_by_label(),
            BTreeMap::from([(&employee, 1), (&person, 2)]),
        );
    }

    #[test]
    fn account_ids_print_as_the_letterhead_names_them() {
        let letterhead = letterhead()
            .with_names([("ada@example.com", "Ada Lovelace")])
            .with_name("redactor@example.com", "Records Office");
        let view = View::new(&every_section(), &letterhead, &history(), false);

        let who: Vec<&str> = view.activity.iter().map(|e| e.who.as_str()).collect();
        assert_eq!(
            who,
            [
                "Ada Lovelace",
                "Ada Lovelace",
                "grace@example.com",
                "Records Office",
            ],
            "the host's event, a reviewer, and the redactor by name; an \
             id with no name as it is",
        );
        let redacted_by = view.facts.iter().find(|f| f.label == "Redacted by");
        assert_eq!(
            redacted_by.map(|f| f.value.as_str()),
            Some("Records Office")
        );
    }

    /// Every character `document` draws, in order, without the whitespace
    /// between runs.
    fn drawn(document: &PagedDocument) -> String {
        fn walk(frame: &typst::layout::Frame, out: &mut String) {
            for (_, item) in frame.items() {
                match item {
                    typst::layout::FrameItem::Group(group) => walk(&group.frame, out),
                    typst::layout::FrameItem::Text(text) => {
                        out.extend(text.text.chars().filter(|c| !c.is_whitespace()));
                    }
                    _ => {}
                }
            }
        }
        let mut out = String::new();
        for page in document.pages() {
            walk(&page.frame, &mut out);
        }
        out
    }

    #[test]
    fn the_status_follows_the_host_s_approval() {
        let full = every_section();
        for (approval, status) in [
            (
                CertificateApproval::Superseded,
                CertificateStatus::Superseded,
            ),
            (CertificateApproval::Approved, CertificateStatus::Complete),
            (CertificateApproval::Pending, CertificateStatus::NeedsReview),
            (
                CertificateApproval::Untracked,
                CertificateStatus::NeedsReview,
            ),
        ] {
            let letterhead = letterhead().with_approval(approval);

            let document = full
                .typeset(&letterhead, NONE)
                .unwrap_or_else(|err| panic!("{approval:?} typesets: {err}"));
            assert_eq!(
                drawn(&document).contains("Alaterapprovedredactionofthisdocumentreplacesthisone."),
                status == CertificateStatus::Superseded,
                "{approval:?}: only a superseded release says what replaced it",
            );

            let view = View::new(&full, &letterhead, NONE, false);
            assert_eq!(view.status, status, "{approval:?}");
            assert!(
                view.visible.rows.iter().any(|row| row.flag),
                "{approval:?}: the unmatched finding stays flagged in the table",
            );
        }
    }

    #[test]
    fn everything_withheld_is_complete() {
        let view = View::new(&certificate(3), &Letterhead::new("nvisy.com"), NONE, false);
        assert_eq!(view.status, CertificateStatus::Complete);
        assert!(view.visible.rows.is_empty());
    }

    #[test]
    fn a_page_needs_no_verify_link() {
        certificate(1)
            .typeset(&Letterhead::new("nvisy.com"), NONE)
            .expect("typesets without a reference, a link, or a QR code");
        certificate(1)
            .typeset(&Letterhead::new("nvisy.com").without_logo(), NONE)
            .expect("typesets without a logo, the issuer's name alone");
    }

    #[test]
    fn an_event_in_another_year_shows_its_year() {
        let history = [HistoryEvent::new(
            "2025-12-30T16:20:00Z".parse().unwrap(),
            "ada@example.com",
            "uploaded the file".to_owned(),
        )];
        let view = View::new(
            &certificate(1),
            &Letterhead::new("nvisy.com"),
            &history,
            false,
        );
        let days: Vec<&str> = view.activity.iter().map(|e| e.day.as_str()).collect();
        assert_eq!(days, ["30 Dec 2025", "1 Dec"]);
    }

    #[test]
    fn many_labels_run_onto_further_pages() {
        let mut value = serde_json::to_value(certificate(120)).expect("serializes");
        for (i, finding) in value["withheld"]
            .as_array_mut()
            .expect("a list")
            .iter_mut()
            .enumerate()
        {
            finding["label"] = serde_json::json!(format!("label_{i}"));
        }
        let long: Certificate = serde_json::from_value(value).expect("well-formed");

        let letterhead = letterhead();
        let short = certificate(3).typeset(&letterhead, NONE).expect("typesets");
        let long = long.typeset(&letterhead, NONE).expect("typesets");
        assert_eq!(short.pages().len(), 1);
        assert!(long.pages().len() > 1, "{} pages", long.pages().len());
    }

    #[test]
    fn a_value_is_printed_not_evaluated() {
        // A file named like Typst markup must not run as markup: the
        // template reads it as data.
        let mut certificate = certificate(1);
        let name = "#panic(\"injected\")*bold*.pdf";
        certificate.document.name = name.into();
        certificate
            .typeset(
                &Letterhead::new("#panic()")
                    .with_reference("*CERT*")
                    .with_verify_url("https://nvisy.com/#panic()"),
                &[HistoryEvent::new(
                    "2026-11-30T16:20:00Z".parse().unwrap(),
                    "#panic()",
                    "#panic(\"action\")".to_owned(),
                )],
            )
            .expect("every value prints as written");
    }

    /// A file named in each script the `noto` feature adds: every character is
    /// in some loaded font, so none prints as a box.
    #[cfg(feature = "noto")]
    #[test]
    fn every_bundled_script_prints() {
        let names = [
            "契約書.pdf",
            "合同书.pdf",
            "合約書.pdf",
            "계약서.pdf",
            "عقد.pdf",
            "חוזה.pdf",
            "अनुबंध.pdf",
            "চুক্তি.pdf",
            "ஒப்பந்தம்.pdf",
            "สัญญา.pdf",
            "պայմանագիր.pdf",
            "ხელშეკრულება.pdf",
        ];
        for name in names {
            let missing: Vec<char> = name
                .chars()
                .filter(|&c| {
                    !FONTS
                        .1
                        .iter()
                        .any(|font| font.info().coverage.contains(u32::from(c)))
                })
                .collect();
            assert!(missing.is_empty(), "{name}: no font has {missing:?}");

            let mut certificate = certificate(1);
            certificate.document.name = name.into();
            certificate
                .typeset(&letterhead(), NONE)
                .unwrap_or_else(|err| panic!("{name}: {err}"));
        }
    }

    #[test]
    fn times_follow_the_letterhead_zone() {
        let at: Timestamp = "2026-12-01T10:56:00Z".parse().unwrap();
        let karachi = TimeZone::get("Asia/Karachi").unwrap();
        assert_eq!(zoned(at, &karachi, "%H:%M"), "15:56");
        assert_eq!(zone_note(at, &karachi), "Times in Asia/Karachi (UTC+05:00)");
        assert_eq!(zone_note(at, &TimeZone::UTC), "Times in UTC");

        // A zone with no name, such as a fixed offset, is its offset.
        let fixed = TimeZone::fixed(jiff::tz::offset(5));
        assert_eq!(zoned(at, &fixed, "%H:%M"), "15:56");
        assert_eq!(zone_note(at, &fixed), "Times in UTC+05:00");
        assert_eq!(
            zone_note(at, &TimeZone::fixed(jiff::tz::offset(0))),
            "Times in UTC",
        );
    }
}
