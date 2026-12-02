# elide-runtime-certificate

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

Redaction certificates for Elide Runtime: the record anonymize
issues with a redacted file, and its PDF.

## Overview

A certificate says what was withheld from a document and why,
without the values, so it can be handed to whoever receives the
redacted file. It names the file read and the file written by their
SHA-256 digests, each policy it ran under by a digest of its content,
what the caller asserted about the document, and elide's own
certificate, tied to the applied report it was read from.

The engine issues certificates; this crate defines them. The types
depend on elide and the wire schema and nothing else, so the engine
takes them without a typesetter.

With the pdf feature, on by default, a certificate renders as a
PDF/A-2b summary, usually one page: the file's status and digests, its
activity, and its findings counted by label, with any finding no
rule matched flagged. The host supplies a letterhead: its name and
logo, the certificate's reference, a verification link drawn as a QR
code for the full list of findings, events only it saw such as an
upload, and the time zone its readers use. The same certificate on
the same letterhead always renders the same bytes.

The page is set in Inter and JetBrains Mono, which cover Latin,
Greek, Cyrillic, and Vietnamese. The noto feature adds Noto Sans
fallbacks for Chinese, Japanese, Korean, Arabic, Hebrew, Devanagari,
Bengali, Tamil, Thai, Armenian, and Georgian, so a file or a person
named in one of those scripts prints legibly rather than as empty
boxes; it adds about 20 MB, so it is off by default. Every font is
bundled under the SIL Open Font License.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Changelog

See [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history.
