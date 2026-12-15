# elide-runtime-certificate

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

Redaction certificates: the record anonymize issues with a redacted file, and its PDF.

## Overview

A certificate says what was withheld from a document and why, without
the values, so it can be handed to whoever receives the redacted file:
a court, a records requester, a regulator. It names:

- the file anonymize read, by a sealed digest, and the file it wrote,
  by its SHA-256;
- each policy it ran under, by a digest of the policy's content;
- what the caller asserted about the document;
- the applied report it was read from, by id and digest;
- each finding withheld or left visible, why, and who reviewed it, with
  the class of hidden content a flagged finding is;
- the hidden content stripped as the document was read, by class;
- the display name of each label a finding has, from the request's
  catalog or elide's built-ins.

The engine issues certificates with `Certificate::issue`, which reads
each finding off the applied report; elide says whether the output
withholds one, and this crate what a certificate shows of it. The types
depend on elide and the governance schema alone, so the engine takes
them without a typesetter. `withheld_by_label`, `disclosed_by_label`,
and `hidden_by_class` count for a host's own summary, and agree with
the PDF; `label_name` names a label as the PDF does.

## The sealed digest

The recipient of the redacted file knows all of the original but the
withheld values. With a plain digest of the original, they could fill
in a guess at a low-entropy value (a date of birth, an account number),
hash the result, and confirm it. So the certificate carries the
original's digest sealed with a salt the issuer keeps: SHA-256 of the
salt's 32 bytes followed by the file. Whoever the issuer gives the salt
and the file can check it:

```sh
{ printf %s "$SALT" | xxd -r -p; cat original.pdf; } | sha256sum
```

## Activity

`Certificate::activity` gives the document's timeline as data:
the host's own events (`HistoryEvent`s, such as an upload), one entry
per reviewer at their last decision counting the findings and hidden
items they decided on, and one for the redaction counting those it
withheld, in time order. Each entry names its actor by account
id. The host's events carry its own action type, so a host serving the
timeline as JSON can give an enum its clients translate, and keep one
history for both the JSON and the PDF, which prints the same list.

Each entry reads flat, with one `kind`: the host's action when it
serializes as a string (`{ "at", "by", "kind": "uploaded" }`), beside
the runtime's own `reviewed` and `redacted`, which add their
`findings`, and their `hidden` items when any.

## Status

Whether a release was approved happens after the redaction, so it is
the host's to say: a `CertificateApproval` (untracked, pending,
approved, or superseded by a later approved redaction).
`Certificate::status` reads the one `CertificateStatus` the
certificate shows from it: complete, needs review, or superseded. With
approval untracked, a finding no rule matched needs review.

## The PDF

With the `pdf` feature, on by default, a certificate renders as a
PDF/A-2b summary, usually one page: the file's status and digests, its
activity, the findings detection or review made counted by label,
with any finding no rule matched flagged, and its hidden content
counted by class, removed or kept.

The host supplies a `Letterhead`: its name and logo, the certificate's
reference, a verification link drawn as a QR code, display names for
the account ids the certificate records, and the time zone its readers
use. It passes its history alongside, the same slice `activity` takes,
and the page prints each host action by its `Display`. The same
certificate on the same letterhead, with the same history, always
renders the same bytes.

The page is set in Inter and JetBrains Mono, which cover Latin, Greek,
Cyrillic, and Vietnamese. The `noto` feature adds Noto Sans fallbacks
for Chinese, Japanese, Korean, Arabic, Hebrew, Devanagari, Bengali,
Tamil, Thai, Armenian, and Georgian, so a file or a person named in one
of those scripts prints legibly rather than as empty boxes. It adds
about 20 MB, so it is off by default. Every font is bundled under the
SIL Open Font License.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)
