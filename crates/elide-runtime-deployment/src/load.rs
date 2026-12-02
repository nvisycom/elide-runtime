//! Reading a configuration document: parsing the TOML, expanding
//! `${VAR}` references inside its string values, and deserializing
//! the result.
//!
//! The order is what keeps a variable's value data. The document is
//! parsed first, as the operator wrote it, and only then are string
//! values expanded, one at a time. A value can therefore never become
//! TOML syntax: a variable holding a quote or a newline cannot close
//! its string, add a table, or override another key, and a `${VAR}`
//! in a comment is just a comment.
//!
//! The cost is that a variable fills a string and nothing else: a
//! number, a boolean, or a table cannot come from the environment.
//! That is the shape of what this is for, which is keeping secrets
//! out of the file.

use std::borrow::Cow;
use std::ops::Range;

use elide::{Error, Result};
use serde::de::DeserializeOwned;
use toml::Spanned;
use toml::de::{DeTable, DeValue, Deserializer};

/// Read a `W` from the TOML `source`, expanding `${VAR}` in its
/// string values through `lookup`, and turn it into a `T` with
/// `build`.
///
/// `build` is where the value's own checks run. Its errors pass
/// through the same guard as the parser's, since a message naming a
/// component can quote a name expanded from a variable.
///
/// A missing variable is an error, never an empty string. A
/// credential that silently became `""` would be sent to the backend
/// as a credential, and the failure would surface as an
/// authentication error far from its cause.
///
/// # Errors
///
/// Returns [`Configuration`](elide::ErrorKind::Configuration) if
/// `source` is not well-formed TOML, a string value references a
/// variable `lookup` cannot resolve or writes a malformed reference,
/// or the expanded document does not deserialize as a `W`. Each
/// names the line and column in `source` it arose at. Returns what
/// `build` returns otherwise, withheld if it would quote an expanded
/// value.
pub(crate) fn from_toml<W: DeserializeOwned, T>(
    source: &str,
    mut lookup: impl FnMut(&str) -> Option<String>,
    build: impl FnOnce(W) -> Result<T>,
) -> Result<T> {
    // Nothing is expanded yet, so every byte a syntax error quotes is
    // the operator's own.
    let mut document = DeTable::parse(source).map_err(|err| {
        let location = err.span().map(|span| at(source, &span)).unwrap_or_default();
        Error::configuration(format!("{}{location}", err.message()))
    })?;
    let mut expanded = Expanded::default();
    for (_, value) in document.get_mut().iter_mut() {
        expand(value, source, &mut lookup, &mut expanded)?;
    }
    let wire = W::deserialize(Deserializer::from(document))
        .map_err(|err| toml_error(&err, source, &expanded))?;
    build(wire).map_err(|err| {
        if expanded.quoted_in(&err.to_string()) {
            Error::new(
                err.kind(),
                "the deployment is refused (details withheld: the reason quotes a value \
                 expanded from a variable)",
            )
        } else {
            err
        }
    })
}

/// What expansion substituted, so an error can tell whether it might
/// quote any of it.
#[derive(Default)]
struct Expanded {
    /// The span of every expanded string, and of every table and array
    /// containing one: an error raised against a container can quote
    /// any value inside it, while its span may cover only a header.
    spans: Vec<Range<usize>>,
    /// Every value a variable resolved to.
    values: Vec<String>,
}

impl Expanded {
    /// Whether `message` quotes an expanded value, as written or
    /// escaped the way `Debug` writes it.
    ///
    /// An empty value is skipped: every message contains it.
    fn quoted_in(&self, message: &str) -> bool {
        self.values
            .iter()
            .filter(|value| !value.is_empty())
            .any(|value| {
                let escaped = format!("{value:?}");
                message.contains(value.as_str()) || message.contains(&escaped[1..escaped.len() - 1])
            })
    }

    /// Whether `err` might quote something expanded.
    fn reaches(&self, err: &toml::de::Error) -> bool {
        if self.values.is_empty() {
            return false;
        }
        let quoted = self.quoted_in(err.message());
        let spanned = match err.span().filter(|span| !span.is_empty()) {
            Some(span) => self
                .spans
                .iter()
                .any(|value| value.start < span.end && span.start < value.end),
            None => true,
        };
        quoted || spanned
    }
}

/// Expand every string in `value`, recording the span of each one
/// that changed in `expanded`.
///
/// Returns whether anything in `value` was expanded.
fn expand(
    value: &mut Spanned<DeValue<'_>>,
    source: &str,
    lookup: &mut impl FnMut(&str) -> Option<String>,
    expanded: &mut Expanded,
) -> Result<bool> {
    let span = value.span();
    let changed = match value.get_mut() {
        DeValue::String(text) => {
            let values = &mut expanded.values;
            let mut recording = |key: &str| {
                let value = lookup(key)?;
                values.push(value.clone());
                Some(value)
            };
            let result = interpolate(text, &mut recording)
                .map_err(|why| Error::configuration(format!("{why}{}", at(source, &span))))?;
            match result {
                Cow::Owned(result) => {
                    *text = Cow::Owned(result);
                    true
                }
                Cow::Borrowed(_) => false,
            }
        }
        DeValue::Array(items) => {
            let mut changed = false;
            for item in items.iter_mut() {
                changed |= expand(item, source, lookup, expanded)?;
            }
            changed
        }
        DeValue::Table(table) => {
            let mut changed = false;
            for (_, item) in table.iter_mut() {
                changed |= expand(item, source, lookup, expanded)?;
            }
            changed
        }
        DeValue::Integer(_) | DeValue::Float(_) | DeValue::Boolean(_) | DeValue::Datetime(_) => {
            false
        }
    };
    if changed {
        expanded.spans.push(span);
    }
    Ok(changed)
}

/// Expand `${VAR}` references in one string value, resolving each
/// through `lookup`. Borrowed back unchanged when it references
/// nothing.
///
/// Not recursive: a value containing `${...}` is left alone, so a
/// credential that happens to look like a reference cannot cause a
/// second lookup. `$${VAR}` is an escaped literal `${VAR}`, for the
/// rare value that needs the text itself.
///
/// # Errors
///
/// Returns why the value cannot expand: a reference `lookup` cannot
/// resolve, or an unterminated or empty `${`.
fn interpolate<'s>(
    source: &'s str,
    lookup: &mut impl FnMut(&str) -> Option<String>,
) -> std::result::Result<Cow<'s, str>, String> {
    if !source.contains("${") {
        return Ok(Cow::Borrowed(source));
    }

    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(at) = rest.find("${") {
        // `$${...}` is the escape: keep the `${...}` text itself.
        if at > 0 && rest.as_bytes()[at - 1] == b'$' {
            out.push_str(&rest[..at - 1]);
            let inner = &rest[at + 2..];
            // An escape with no closing brace of its own is refused
            // rather than ending at a later reference's brace.
            let Some(end) = inner.find('}') else {
                return Err(unterminated(&rest[at..]));
            };
            if inner[..end].contains("${") {
                return Err(unterminated(&rest[at..]));
            }
            out.push_str(&rest[at..=at + 2 + end]);
            rest = &inner[end + 1..];
            continue;
        }
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let Some(end) = after.find('}') else {
            return Err(unterminated(&rest[at..]));
        };
        let key = &after[..end];
        if key.is_empty() {
            return Err(
                "empty interpolation `${}`: name the variable to read, or escape the \
                        text as `$${}`"
                    .to_owned(),
            );
        }
        let value = lookup(key).ok_or_else(|| {
            format!(
                "`${{{key}}}` is referenced but `{key}` is not set. Set it, or remove the \
                 reference: an unset variable is never treated as empty, since an empty \
                 credential would reach the backend as a credential."
            )
        })?;
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(Cow::Owned(out))
}

/// Why an interpolation starting at `at` is refused.
fn unterminated(at: &str) -> String {
    let shown: String = at.chars().take(24).collect();
    format!("unterminated interpolation starting at `{shown}`: expected a closing `}}`")
}

/// A TOML error as a configuration error that carries no expanded
/// text.
///
/// The message may quote the value at fault, `invalid type: string
/// "sk-…", expected f32`, so it is withheld whenever it might reach
/// something expanded (see [`Expanded::reaches`]). Otherwise every
/// byte it can quote is the operator's own.
///
/// The location points into `source`, the file as written, and is
/// left out for an error without a span. Serde drops the spans of a
/// flattened struct's fields, so every error inside a component's
/// backend arrives that way, and gets no location rather than a
/// wrong one.
fn toml_error(err: &toml::de::Error, source: &str, expanded: &Expanded) -> Error {
    let what = if expanded.reaches(err) {
        "a value does not fit the schema (details withheld: the document expands a variable \
         there)"
    } else {
        err.message()
    };
    let location = err
        .span()
        .filter(|span| !span.is_empty())
        .map(|span| at(source, &span))
        .unwrap_or_default();
    Error::configuration(format!("{what}{location}"))
}

/// ` at line L, column C`, for the start of `span` in `source`.
fn at(source: &str, span: &Range<usize>) -> String {
    let before = &source[..span.start.min(source.len())];
    let line = 1 + before.bytes().filter(|&b| b == b'\n').count();
    let column = 1 + before.rsplit('\n').next().map_or(0, |l| l.chars().count());
    format!(" at line {line}, column {column}")
}
