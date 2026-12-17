# elide-runtime-governance

[![Build](https://img.shields.io/github/actions/workflow/status/nvisycom/elide-runtime/build.yml?branch=main&label=build%20%26%20test&style=flat-square)](https://github.com/nvisycom/elide-runtime/actions/workflows/build.yml)

The request-side vocabulary: policies, scopes, rules, predicates, and redactions.

## Overview

A policy declares named label scopes (what to detect, at least one
label), rules (what to do), and a fallback (what happens to anything
no rule claimed, with an operator for every modality). A request
submits at least one policy, in precedence order. The engine walks
them and, within each policy, walks its rules in order and runs the
first matching rule's action.

This crate is plain data that serializes. `elide-runtime` takes it as
request schema, and a consumer can depend on it alone to author
policies without the engine.

## Precedence

Every policy's rules run before any fallback, so a fallback runs only
when no rule in any policy matched, and only on labels its own policy
scopes. The first policy scoping the entity's label decides it, in
whatever modality the entity turns up: nothing a policy scopes passes
unredacted unless a rule keeps it. The default `Fallback` leaves nothing
in any modality, and `Fallback::keep` leaves everything to the rules.

Scopes let a policy detect more than its rules act on: scope a whole
regulatory category, write rules for the labels that need special
treatment, and let the fallback sweep the rest.

## Rules

A rule pairs an entity-match predicate, which may name a scope, with a
redaction for each modality: remove, cover, mask, replace, hash,
encrypt, blur, pixelate, and more. A rule can cite the regulation it
applies, and the certificate prints that citation beside every finding
it withheld.

## Recognition

A request can introduce its own vocabulary: labels elide does not ship,
such as an employee id or a client codename, and how to find them, by a
regular expression or a whole-word term list. It is per request rather
than per policy: policies decide what happens to sensitive data, and
this decides what the engine can find. The engine records it on the
pending report, so anonymize resolves the same labels analyze found.

## Project

- **Changelog**: [CHANGELOG.md](../../CHANGELOG.md) for release notes and version history
- **Contributing**: [CONTRIBUTING.md](../../CONTRIBUTING.md) for setup, local CI targets, and the pull-request process
- **License**: Apache 2.0, see [LICENSE](../../LICENSE)

## Support

- **Documentation**: [docs.nvisy.com](https://docs.nvisy.com)
- **Issues**: [GitHub Issues](https://github.com/nvisycom/elide-runtime/issues)
- **Email**: [hello@nvisy.com](mailto:hello@nvisy.com)
