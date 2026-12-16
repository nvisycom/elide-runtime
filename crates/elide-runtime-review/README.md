# elide-runtime-review

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

Reviewer decisions over an analyzed document: add, retag, suppress, and what happens to hidden content.

## Overview

An analyzed document goes to a person before it is redacted, and what
they decide lands here:

- an **add** records a detection recognition missed, sourced from a
  person rather than a model;
- a **retag** corrects what an existing detection is;
- a **suppress** leaves an existing detection unredacted, as a false
  positive.

Edits are a list rather than one decision per entity, because they
feed independent channels: a retag corrects what a detection is, while
a suppress decides what happens to it. Both at once is a reviewer
doing two legitimate things. Two answers to the same question are a
contradiction, and validation rejects them rather than letting one
silently win.

## Hidden content

Hidden content the request flags (document properties, comments,
tracked changes) is decided separately, by item: remove one that would
be kept, keep one that would be removed, or remove them all. Each
decision is recorded on the report's trail, and the latest about
an item wins. The plan of what a pass removes, which the reviewer
previews and the anonymizer runs, lives here too.

## What a reviewer sees

`ReportSummary` is the report as a review screen reads it: every part,
its kind, and its entities, without their trails, and leaving out what
detection dropped. Each entity carries what it says (label, location,
confidence, language, as elide reads them from its trail), whether a
reviewer suppressed it, every origin it came from (a pattern or model
recognition, a flagged item of hidden content, or a reviewer's
inclusion), and, for a flagged item, the kind of hidden content it is.

## Who decided

An edit says what was decided and why, not who decided it. The host
names the reviewer when it applies the edits, from however it
authenticated them, so a request body cannot claim to be someone else.
A reason is printed on the certificate as written, so it should not
repeat the value it is about.

## Two halves

The data half stands alone: `Edit` and `EditSet` deserialize and
validate with no engine in sight, which is what an HTTP layer needs
when it accepts a reviewer's edits before it has anything to apply them
to. Applying is the other half: the edits become one elide review of
the report, which elide checks whole before recording any of it.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)
