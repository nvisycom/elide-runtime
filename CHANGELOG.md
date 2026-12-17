# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

Nothing has been released yet, so this describes what the workspace
does today rather than how it got here.

### Crates

- **elide-runtime** — the stateless engine and the umbrella entry
  point: decode, analyze, review, anonymize. Re-exports what the other
  crates define, so a host reaches everything from here, and elide
  itself whole as `elide`. No crate mirrors elide's types one by one:
  a host names them through that path, so they are always the version
  the engine was built with. A pending report and an anonymized
  document export as flat CSV tables, optionally zipped, behind the
  `export-csv` and `export-zip` features; as JSON they are plain
  `serde_json`, and a pending report reads back through
  `Schema::read`. The `test-util` feature exposes elide's ready-made
  documents as `elide::test_util`, for a host's own tests.
- **elide-runtime-deployment** — what an operator decides once: which
  NER, LLM, OCR and STT backends exist, how to reach them, and which a
  caller may select, loadable from TOML with `${VAR}` expanded inside
  string values, after the file is parsed, so a variable can never add
  or override configuration. Every
  `Deployment` is validated however it is made, serde included, and
  every failure is an elide `Configuration` error. An LLM recognizer
  attached to no modality is refused there, not on every request.
- **elide-runtime-provider** — turns a deployment into the backends it
  names, and the per-modality orchestrator built from them. A request
  toggles them; it does not choose them.
- **elide-runtime-governance** — the wire schema for what happens to sensitive
  data: policies, scopes, rules, predicates, operator specs, and the
  vocabulary a request introduces. The default `Fallback` leaves nothing
  of an entity in any modality: text and cells removed, an image
  region covered, an audio interval silenced.
- **elide-runtime-core** — the primitives every runtime crate shares
  and none owns: what a caller asserts about a document, the SHA-256
  a file is identified by, and the one walk over every modality.
- **elide-runtime-template** — ready-to-run policy postures for HIPAA
  §164.514, GDPR Article 9, PCI DSS §3.3.1/§3.5.1 and CCPA. Each
  carries its own version and the effective date of the text it
  encodes, independent of the crate release. Its policy records the exact
  template and version it came from, option included, and its id
  is derived from the template's own, so every posture has a
  distinct, reproducible identity. Choosing a template refuses an
  option it does not know.
- **elide-runtime-review** — reviewer edits over a report: add, retag,
  suppress, and remove, keep or remove all hidden content. Validated
  against the report, then applied as one elide review under the
  actor the host authenticated, so a set that cannot apply in full
  applies not at all, and an edit cannot claim to be someone else's.
  `ReportSummary` summarizes a report's entities for a review screen,
  part by part with each part's kind, without their trails and
  without what detection dropped: each with elide's own fields,
  whether it is suppressed, its origins, and, for a flagged item,
  the kind of hidden content it is.

### Detection and redaction

- One entity model across text, tabular data, images and audio, so an
  operator written once serves every modality.
- Layered detection: regex, dictionary and checksum patterns first,
  then NER, OCR, VLM and LLM recognition for what deterministic
  methods cannot reach. Language, OCR and speech enrichers feed the
  text they produce back through the same pipeline.
- Context-aware scoring, with overlapping findings reconciled into one
  deduplicated entity set. A finding nested inside one the catalog
  declares, and no more confident, is part of it: `British` in
  `British Pound` is the currency's name, not a nationality.
  Redaction follows the outer finding, so a label a policy scopes
  without a rule to redact it also leaves what it contains, which the
  pending report lists as unhandled.
- Operators: remove, mask, replace, truncate, HMAC, hash, generalize
  and clamp text; cover, blur and pixelate image regions; remove,
  cover (silence) and beep audio; drop tabular rows and columns. Encryption and pseudonymization
  round-trip.
- Codecs read and rewrite TXT, CSV, JSON, XML, HTML, PDF, DOCX,
  PPTX, XLSX, images (PNG, JPEG, TIFF) and audio (WAV, MP3), changing
  only the redacted spans. `codec-mp3` and `codec-pdf-render` stay
  opt-in: MP3 patent licensing may not be satisfiable downstream, and
  PDF rasterisation pulls in a native dependency.
- Per-format codec settings on `CodecParams`: how a PDF rasterises,
  and whether a CSV has a header row and what separates its fields.
  Each defaults to the codec's own behaviour, and a request that sets
  none shares the prebuilt format registry.
- Hidden content is named by its kind (`properties`, `comment`,
  `revision`, `script`, `thumbnail`, …), and a request's
  `HiddenContentPolicy`, elide's own, strips, scans or flags each
  kind. By default, as in elide, every kind is stripped at decode, so
  nothing hidden reaches the output unless a request asks for it.
  Content a format cannot keep, and anything that runs or signs, is
  stripped whatever is asked, and the report lists what was.
- Each flagged item (a property, a comment, a tracked change) is an
  entity. Analyze marks an item sensitive when the request declares
  its label or a recognizer finds something in its value, and
  `PendingReport::hidden_content` lists every item with its kind,
  its format's name for it, and that verdict. Anonymize removes the
  sensitive items whole and keeps the rest, unless a reviewer removes
  or keeps one, or removes them all; `hidden_content_after` previews
  a review's decisions without applying them. Scanned content is
  detected like the body and redacted by the policies.

### What a request supplies

- **Policies** say what happens to sensitive data: scopes naming the
  labels the policy acts on, at least one, rules within them, and a
  fallback for what no rule claimed, naming an operator for every
  modality, so nothing a policy scopes passes unredacted unless a rule
  keeps it. A request carries at least one policy. A reviewer's
  addition or relabel is redacted like a detection, and anonymize
  refuses one under a label no policy scopes, which nothing could
  redact: keeping an entity is what a suppression says.
- **`RequestContext`** says what the caller asserts about this
  document and this run at analyze — languages and jurisdictions, how
  the bytes decode, what becomes of its hidden content, which
  recognizers run, and the vocabulary the request introduces beyond
  elide's shipped labels. Anything two
  callers sharing one engine could disagree about lives here rather
  than on the provider.
- **`AnonymizeRequest`** says what the caller asks of anonymize: the
  policies to apply, the key a keyed operator resolves through, and
  who is running the redaction, whom the certificate names.
- Every JSON and TOML field is snake_case, matching elide's report,
  trail and certificate, and the inference services' contracts.
- A policy, and everything inside it, refuses a field it does not
  know, as do a `Recognition`, a document's context, and a reviewer's
  edits: a misspelled `fallback` is an error, not a policy that
  silently redacts less, and a misspelled `label` is not a retag that
  changes nothing. An edit is tagged by `kind`, like every other
  tagged value. A rule's `dispatch` and a matcher's `match_on` are
  nested objects rather than flattened into their parent, and a
  predicate's members are `predicates` (in `all` and `any`) and
  `predicate` (in `not`), with a co-reference matching its `cluster`.
  Codec parameters, a request's key config, and a pending report being
  restored are as strict. So is an operator or backend that takes no
  options (`{"kind": "keep", "sigma": 4}` is refused), and a clamp
  bucket: one holding `format` holds nothing else.
- A **`Recognition`** introduces labels elide does not ship, and
  matchers — a regex or a term list — that find them. A label without
  a matcher is legitimate: it joins the catalog for a reviewer to add
  entities under, and nothing detects it automatically. A request
  declares at most 64 matchers, each detecting a label the request
  introduces, with between one and 4096 terms; the governance crate
  refuses anything else when it compiles the request's catalog, before
  a regex is built.
- Every check on what a policy or a request declares runs in one
  place, when the catalog compiles: a clamp side setting its threshold
  without its bucket is refused there, naming the policy.

### Auditing

- Every entity carries its full trail: how it was found, how it was
  scored, and how it was hidden. The trail verifies.
- A pending report carries what the second pass needs and nothing it
  does not: the recognition context, the codec parameters and the
  request's vocabulary, so `anonymize` compiles against the same
  labels and decodes to the same bytes `analyze` did. The
  hidden-content policy is elide's to record, on the report and under
  its digest, and `anonymize` decodes under it from there. The key is
  never recorded.
- A pending report holds three things: the `report`, its `source` (the
  file's SHA-256 and the salt its certificate is sealed with), and
  what anonymize `replay`s (the caller's context, vocabularies, and
  codec settings). `AnalyzedDocument`, `AnonymizedDocument` and the
  registered components are the engine's, and no longer sit beside it.
- A pending report records the SHA-256 of the file analyzed, and
  `anonymize` refuses any other file, or the same bytes read as
  another format, since the pending report's offsets would land on
  different content. The pending report is tied to the bytes, not the
  file's name: a file renamed between the passes still redacts, and
  the certificate records the name it was given at anonymize.
- A report covers one document, as elide's does: a part is addressed
  by its path within the document, `[]` for the document's own
  content, in the CSV export, a reviewer's `add`, and the
  certificate's findings.
- A pending report, and the artifacts beside it, read back only
  against the digest it had when it was written, so one changed in
  transit — an entity dropped, a trail cut back, a setting swapped —
  is refused. The host keeps the digest where the pending report's
  carrier cannot change it.
- A pending report is an elide `Stored` value: a host reads it back
  with `Schema::read`, as it does a report, a review or artifacts,
  under the registry it reads them with, and `Schema::json_schema`
  describes it under that registry.
- The CSV export and `PendingReport::unhandled` walk every entity
  through elide's modality-free view, so a modality elide adds appears
  in them without a change here.
- Detections no policy acted on are reported rather than left silent.
- `anonymize` issues a `Certificate` to hand over with the redacted
  file: each finding withheld or left visible and why, without the
  values, who reviewed it, and the hidden content stripped, plus the
  SHA-256 of the file written, the applied report it was read from by
  id and digest, each policy it ran under with a digest of its
  content, and what the caller asserted. The runtime builds it,
  asking elide only whether the output withholds each entity. The
  file read is named by a sealed digest, SHA-256 of a random salt
  then the file: a plain one would let the recipient confirm a guess
  at a withheld value. Analyze draws the salt and the pending report
  keeps it, so the issuer can show the certificate covers an original
  by handing over both. A flagged finding names the kind of hidden
  content it is; stripped content is counted by kind, naming no
  part; and a reviewer's reason appears as written, so it should
  never quote what was withheld. Each label a finding has carries its
  display name from the request's catalog, so a label the request
  introduced reads as it declared it, or else from elide's built-ins,
  so a flagged item's format label reads by name though the request
  never scoped it; a label without a name reads as its id.
- `elide-runtime-certificate` defines the certificate, depending on elide
  and the wire schema alone; the engine takes it without its `pdf`
  feature. With the feature, on by default, a certificate renders as
  a PDF/A-2b summary, usually one page, typeset with Typst: the
  file's status and digests, its activity, the findings detection or
  review made counted by label, each by its display name, with any
  finding no rule matched flagged, and its hidden content counted by
  kind, removed (stripped or redacted) or kept. The host adds its
  own name and logo, the certificate's reference, a verification link
  drawn as a QR code for the full list of findings, events such as an
  upload, and the time zone its readers use; the same certificate
  always renders the same bytes.
- The certificate's `noto` feature bundles Noto Sans fallbacks, so a
  name in Chinese, Japanese, Korean, Arabic, Hebrew, Devanagari,
  Bengali, Tamil, Thai, Armenian, or Georgian prints in its own
  script rather than as empty boxes. Off by default: it adds about
  20 MB.
- `elide-runtime` forwards both as `certificate-pdf` and
  `certificate-noto`, so a host renders certificates without
  depending on the certificate crate itself.

### Inference

- Model services live in [`packages/`](packages) and are reached over
  HTTP. The engine ships clients for them, and any service
  reproducing the wire contract is a drop-in replacement, including
  self-hosted models and weights.

[Unreleased]: https://github.com/nvisycom/elide-runtime/commits/main
