# elide-runtime-template

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

Ready-to-run policy templates for common regulatory postures.

## Overview

Each template packages a regulatory posture as engine-ready data: the
labels the regulation targets, the operator applied to each, and the
identity an audit keys on (an id, a display name, a semver version, and
the effective date of the regulatory text). Where a regulation permits
more than one operator, the template offers the shipped choices as
options.

Templates are plain data. A caller submits one to the engine as it is,
or changes the returned policy where its own posture differs from the
shipped default.

## What's covered

Four regulatory postures across eleven variants:

- **HIPAA §164.514 de-identification.** All three methods the rule
  permits:
  - *Safe Harbor*: removal of the fixed 18 identifiers.
  - *Limited Data Set*: a narrower removal that keeps dates, ages, and
    coarse geography, for research handoffs under a Data Use Agreement.
  - *Expert Determination*: an identity-preserving pseudonymization
    scaffold. A qualified statistician must attest that the
    re-identification risk is very small before the output counts as
    de-identified.
- **GDPR Article 9 special-category data.** Erasure, the default where
  there is no lawful basis, and pseudonymization, which needs an
  Article 9(2) basis established out of band.
- **PCI DSS.**
  - *§3.5.1 Primary Account Number rendering*: four variants covering
    the truncation and keyed-hash approaches it permits. Keep the BIN
    and last four; keep the last four only (the stricter §3.5.1.1
    posture, required when a hashed copy of the same PAN exists in the
    environment); HMAC-SHA-256; and HMAC-SHA-512. The HMAC variants
    need a key with each anonymize call.
  - *§3.3.1 Sensitive Authentication Data erasure*: card verification
    codes, track data, and PIN blocks may not be stored after
    authorization, so the posture is erasure rather than rendering.
    Card verification codes are covered today.
- **CCPA.** The personal-information categories of Cal. Civ. Code
  §1798.140.

## Versioning

Each template carries its own version beside the effective date of the
regulatory text it encodes, both independent of the crate's release. A
deployment moving between revisions of a regulation pins the template
version per document class, rather than pinning the crate.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)
