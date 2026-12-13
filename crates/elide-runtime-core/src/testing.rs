//! Assertions for the runtime crates' tests, behind the `testing` feature.
//!
//! A crate turns the feature on in its dev-dependencies only, so no production
//! build carries them.

use elide::{Error, ErrorKind};

/// The error `$result` holds, or a panic saying `$why` (formatted like
/// `panic!`) when it holds a value.
///
/// A macro rather than `Result::expect_err`, which needs the value to be
/// `Debug`: a pending report, an analysis, or a redacted file is not. It takes
/// any expression, an `.await` included.
///
/// ```
/// use elide::{Error, ErrorKind};
///
/// let refused: Result<(), Error> = Err(Error::malformed("no"));
/// let err = elide_runtime_core::expect_err!(refused, "must be refused");
/// assert_eq!(err.kind(), ErrorKind::MalformedInput);
/// ```
#[macro_export]
macro_rules! expect_err {
    ($result:expr, $($why:tt)+) => {
        match $result {
            Ok(_) => panic!($($why)+),
            Err(err) => err,
        }
    };
}

/// Assert `$result` holds an error of `$kind` whose message says `$needle`.
///
/// Panics with the optional `$why` (formatted like `panic!`) when it holds a
/// value instead.
///
/// [`expect_err!`] and [`assert_error`] in one step, for a test that needs
/// nothing of the error beyond what it says.
///
/// ```
/// use elide::{Error, ErrorKind};
///
/// let refused: Result<(), Error> = Err(Error::malformed("no tag"));
/// elide_runtime_core::assert_err!(refused, ErrorKind::MalformedInput, "tag");
/// ```
#[macro_export]
macro_rules! assert_err {
    ($result:expr, $kind:expr, $needle:expr $(,)?) => {{
        let (kind, needle) = ($kind, $needle);
        let err = $crate::expect_err!(
            $result,
            "expected a {kind:?} error saying {needle:?}, got a value",
        );
        $crate::testing::assert_error(&err, kind, needle);
    }};
    ($result:expr, $kind:expr, $needle:expr, $($why:tt)+) => {{
        let err = $crate::expect_err!($result, $($why)+);
        $crate::testing::assert_error(&err, $kind, $needle);
    }};
}

/// Assert `err` is of `kind` and its message contains `needle`, or panic.
#[track_caller]
pub fn assert_error(err: &Error, kind: ErrorKind, needle: &str) {
    assert_eq!(err.kind(), kind, "{err}");
    assert!(
        err.to_string().contains(needle),
        "expected the error to say {needle:?}; got: {err}",
    );
}
