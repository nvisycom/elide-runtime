//! Loading a deployment from TOML: that the file reaches the
//! config types intact, and that a missing variable fails loudly
//! rather than becoming an empty credential.
//!
//! Each document lives in `tests/testdata/`, so a fixture reads as
//! the file an operator would actually write.

use elide::ErrorKind;
use elide::primitive::LanguageTag;
use elide_runtime_deployment::Deployment;
use elide_runtime_deployment::component::{Availability, NerBackend};

/// One fixture from `tests/testdata/`.
macro_rules! testdata {
    ($name:literal) => {
        include_str!(concat!("testdata/", $name))
    };
}

/// The whole file reaches the config types: both recognizer
/// lineups, the enricher lineup, and the language candidates.
///
/// Asserted field by field rather than on a debug string, so a
/// field silently dropped by `flatten` is caught rather than
/// hidden in formatting.
#[test]
fn a_full_document_round_trips_into_the_config_types() {
    let deployment = Deployment::from_toml_resolved(testdata!("full.toml"), |key| {
        assert_eq!(key, "OPENAI_KEY", "only the one reference is looked up");
        Some("sk-test".to_owned())
    })
    .expect("loads");

    assert_eq!(deployment.recognizers().ner.len(), 1, "the NER lineup");
    assert_eq!(deployment.recognizers().llm.len(), 1, "the LLM lineup");
    assert_eq!(deployment.enrichers().ocr.len(), 1, "the OCR lineup");
    assert!(
        deployment.enrichers().stt.is_empty(),
        "no STT was configured"
    );

    let ner = &deployment.recognizers().ner[0];
    assert_eq!(ner.name, "medical-ner");
    assert_eq!(ner.tags, ["medical"]);
    assert_eq!(
        ner.backend,
        NerBackend::bento("https://ner.internal", "clinical"),
        "the flattened backend fields survive the nesting",
    );

    assert_eq!(
        deployment
            .enrichers()
            .lingua
            .candidates
            .iter()
            .map(LanguageTag::as_str)
            .collect::<Vec<_>>(),
        ["en", "es"],
        "language candidates reach the deployment, which is what lets a \
         deployment narrow detection at all",
    );
}

/// An unset variable fails the load. The alternative — expanding to
/// `""` — would send an empty credential to the backend and
/// surface as an authentication error far from its cause.
#[test]
fn an_unset_variable_fails_rather_than_becoming_empty() {
    let err = Deployment::from_toml_resolved(testdata!("full.toml"), |_| None)
        .expect_err("must not load");

    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("OPENAI_KEY"),
        "the message must name the variable so an operator can fix it: {err}",
    );
}

/// A document that configures nothing is a valid deployment: the
/// built-in pattern recognizers and language detection need no
/// configuration, so a host wanting only those writes an empty
/// file rather than being forced to name every empty lineup.
#[test]
fn an_empty_document_is_a_valid_deployment() {
    let deployment =
        Deployment::from_toml_resolved(testdata!("empty.toml"), |_| None).expect("loads");

    assert!(deployment.recognizers().ner.is_empty());
    assert!(deployment.recognizers().llm.is_empty());
    assert!(matches!(deployment.availability(), Availability::All));
    assert!(
        deployment.enrichers().lingua.is_unrestricted(),
        "unconfigured language detection stays unrestricted",
    );
}

/// A key the schema does not know is refused rather than ignored.
/// A typo'd `candidate` that silently did nothing would leave
/// detection unrestricted with no diagnostic.
#[test]
fn an_unknown_key_is_refused() {
    let err = Deployment::from_toml_resolved(testdata!("unknown_key.toml"), |_| None)
        .expect_err("must not load");

    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("candidate"),
        "the message must name the offending key: {err}",
    );
}

/// `$${VAR}` is the literal text, never a lookup. Without the
/// escape there is no way to write a value that contains `${`.
#[test]
fn a_doubled_dollar_escapes_the_interpolation() {
    let deployment =
        Deployment::from_toml_resolved(testdata!("escaped_interpolation.toml"), |key| {
            panic!("nothing should be looked up, got {key}")
        })
        .expect("loads");

    assert_eq!(
        deployment.recognizers().ner[0].backend,
        NerBackend::bento("${NOT_A_VAR}", "m"),
    );
}

/// Both rate limits reach the config, with `interval_seconds`
/// defaulting so `requests` alone reads as per-minute.
#[test]
fn a_rate_limit_reaches_the_component() {
    let deployment =
        Deployment::from_toml_resolved(testdata!("rate_limited.toml"), |_| None).expect("loads");

    let limit = deployment.recognizers().ner[0]
        .rate_limit
        .expect("the component carries its limit");
    assert_eq!(limit.requests, 60);
    assert_eq!(limit.interval_seconds, 60, "defaults to per-minute");
    assert_eq!(limit.burst, Some(10));
    assert_eq!(limit.max_concurrent, Some(4));
    assert_eq!(limit.max_batch_size, Some(32));
}

/// A zero batch size is refused for the same reason as a zero rate:
/// `BatchChunked::new` panics on it, so a typo would surface as a
/// panic from inside a request rather than a load error.
#[test]
fn a_zero_batch_size_is_refused_at_load() {
    let err = Deployment::from_toml_resolved(testdata!("zero_batch_size.toml"), |_| None)
        .expect_err("must not load");

    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("max_batch_size"),
        "the message must name the field: {err}",
    );
}

/// A zero rate is refused at load. The decorators it configures
/// panic on zero, so accepting it would turn a typo in a config
/// file into a panic from inside a request.
#[test]
fn a_zero_rate_limit_is_refused_at_load() {
    let err = Deployment::from_toml_resolved(testdata!("zero_rate_limit.toml"), |_| None)
        .expect_err("must not load");

    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("never-runs") && err.to_string().contains("requests"),
        "the message must name the component and the field: {err}",
    );
}

/// Two components sharing a name is refused. A request selects by
/// name, so the duplicate is unreachable and every detection from
/// either would be attributed to the same name.
#[test]
fn a_duplicated_component_name_is_refused() {
    let err = Deployment::from_toml_resolved(testdata!("duplicate_names.toml"), |_| None)
        .expect_err("must not load");

    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("ambiguous"),
        "the message must name the collision: {err}",
    );
}

/// The hosted OCR backend names its cloud in the wire `kind`, so a
/// deployment file says whose infrastructure the document goes to.
/// `document_ai` alone would not.
#[cfg(feature = "google-document-ai")]
#[test]
fn the_cloud_ocr_backend_names_its_vendor() {
    use elide_runtime_deployment::component::OcrBackend;

    let deployment =
        Deployment::from_toml_resolved(testdata!("cloud_ocr.toml"), |_| None).expect("loads");

    assert_eq!(deployment.enrichers().ocr.len(), 1);
    assert!(
        matches!(
            deployment.enrichers().ocr[0].backend,
            OcrBackend::GoogleDocumentAi { .. }
        ),
        "kind = \"google_document_ai\" selects the Google backend",
    );
}

/// An unterminated `$${` is refused, and does not consume the next
/// real reference.
///
/// An escape that ran on to the next `}` would emit the reference
/// after it literally: `${REAL_URL}` would become those characters,
/// never looked up and with no error, which is the literal-credential
/// version of the empty-credential failure expansion refuses.
#[test]
fn an_unterminated_escape_cannot_swallow_the_next_reference() {
    let mut looked_up = Vec::new();
    let result = Deployment::from_toml_resolved(testdata!("unterminated_escape.toml"), |key| {
        looked_up.push(key.to_owned());
        Some("https://resolved.example".to_owned())
    });

    let err = result.expect_err("an unterminated escape must be refused");
    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("unterminated"),
        "the message must say what is wrong: {err}",
    );
    assert!(err.to_string().contains("line 7"), "and where: {err}");
    assert!(looked_up.is_empty(), "nothing was looked up: {looked_up:?}");
}

/// A comment is not a value, so a `${VAR}` in one is never expanded
/// and an unset variable there fails nothing.
#[test]
fn a_reference_in_a_comment_is_left_alone() {
    Deployment::from_toml_resolved(testdata!("commented_reference.toml"), |key| {
        panic!("nothing should be looked up, got {key}")
    })
    .expect("loads");
}

/// `validate` runs on the environment-backed loader too.
///
/// Regression: `from_toml` had its own body that parsed and
/// returned without validating, while `from_toml_resolved`
/// validated. A `requests = 0` therefore loaded through the path
/// real hosts use, and panicked later from inside a request —
/// `RateLimited::new` asserts the rate is non-zero. The two
/// loaders document identical error behaviour, so this pins it.
#[test]
fn the_environment_loader_validates_too() {
    let err = Deployment::from_toml(include_str!("testdata/zero_rate_limit.toml"))
        .expect_err("a zero rate must be refused on every path");

    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("never-runs"),
        "the message must name the component: {err}",
    );
}

/// Every way in validates: deserializing directly refuses what the
/// loaders refuse, so no `Deployment` value can describe a limiter
/// that never admits a call.
///
/// A loader reports the check's own message as a configuration
/// error. Deserializing directly reports it through the
/// deserializer's error, with the same message.
#[test]
fn deserializing_directly_validates_too() {
    let direct = toml::from_str::<Deployment>(testdata!("zero_rate_limit.toml"))
        .expect_err("a zero rate must be refused through serde as well");
    assert!(
        direct.to_string().contains("never-runs"),
        "the message names the component: {direct}",
    );

    let loaded = Deployment::from_toml_resolved(testdata!("zero_rate_limit.toml"), |_| None)
        .expect_err("the loader validates");
    assert_eq!(loaded.kind(), ErrorKind::Configuration);
    assert!(
        loaded.to_string().contains("never-runs"),
        "the message names the component: {loaded}",
    );
}

/// A misspelled lineup key is refused, not ignored.
///
/// Regression: `Recognizers` and `Enrichers` lacked
/// `deny_unknown_fields`, so `[[enrichers.ocrr]]` parsed to an
/// empty deployment and reported success. A deployment believing
/// it had OCR configured would have had none, and every image
/// would come back with no text found — indistinguishable from an
/// image holding no text.
#[test]
fn a_misspelled_lineup_key_is_refused() {
    let err = Deployment::from_toml_resolved(testdata!("unknown_lineup.toml"), |_| None)
        .expect_err("must not load");

    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("ocrr") && err.to_string().contains("ocr"),
        "the message must name the typo and the valid keys: {err}",
    );
}

/// A syntax error keeps its detail and its location.
///
/// The document is parsed before anything is expanded, so a syntax
/// error can quote only the operator's own text, and nothing is
/// looked up for a document that does not parse.
#[test]
fn a_syntax_error_keeps_its_detail_and_location() {
    let err = Deployment::from_toml_resolved(
        "[[recognizers.llm]]\nname = \"x\"\nkind = \"openai\"\napi_key = \"${K}\" oops\n",
        |key| panic!("nothing should be looked up, got {key}"),
    )
    .expect_err("the document is malformed");

    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(err.to_string().contains("line 4"), "{err}");
    assert!(!err.to_string().contains("withheld"), "{err}");
}

/// A malformed language tag is refused at load, at its line.
#[test]
fn a_malformed_language_tag_is_refused_at_load() {
    let err = Deployment::from_toml_resolved(
        "[enrichers.lingua]\ncandidates = [\"en\", \"not a language\"]\n",
        |_| None,
    )
    .expect_err("must not load");

    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("line 2"),
        "the message must locate the tag: {err}",
    );
}

/// A misspelled *backend* key is refused, not ignored.
///
/// Regression: `Component` flattens its backend, and
/// `deny_unknown_fields` is rejected on the outer struct — the
/// flattened fields reach it first and look unknown. But the
/// attribute works on the enum itself, which is where a backend's
/// own keys are declared.
///
/// This one has privacy consequences: a deployment writing
/// `zero_retenton = true` believes it asked Pioneer not to retain
/// document text, and silently got the default.
#[cfg(feature = "pioneer")]
#[test]
fn a_misspelled_backend_key_is_refused() {
    let err = Deployment::from_toml_resolved(testdata!("backend_field_typo.toml"), |_| None)
        .expect_err("must not load");

    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("zero_retenton"),
        "the message must name the typo: {err}",
    );
    assert!(
        err.to_string().contains("zero_retention"),
        "and the key it was meant to be: {err}",
    );
}

/// A backend without options refuses one, through the component's
/// flattened fields as a backend with options does.
#[cfg(feature = "mocks")]
#[test]
fn a_key_on_a_backend_without_options_is_refused() {
    let err = Deployment::from_toml_resolved(
        "[[recognizers.ner]]\nname = \"n\"\nkind = \"mock\"\nmodel = \"m\"\n",
        |_| None,
    )
    .expect_err("a mock takes no model");

    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(err.to_string().contains("model"), "{err}");
}

/// A misspelled key on an LLM component is refused, not ignored.
///
/// Regression: the LLM backend flattens a provider config from elide,
/// which accepted unknown keys, so `modalitiez` loaded and the
/// component silently attached to text only. The component's own
/// `modalities` is consumed first, so it still loads beside a provider
/// that now refuses whatever is left over.
#[test]
fn a_misspelled_llm_key_is_refused() {
    let llm = |extra: &str| {
        format!(
            "[[recognizers.llm]]\nname = \"local\"\nkind = \"ollama\"\nmodel = \"llama3\"\n{extra}"
        )
    };
    Deployment::from_toml_resolved(&llm("modalities = [\"text\", \"image\"]\n"), |_| None)
        .expect("the component's own key loads beside the provider's");

    let err = Deployment::from_toml_resolved(&llm("modalitiez = [\"text\"]\n"), |_| None)
        .expect_err("must not load");
    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("modalitiez"),
        "the message must name the typo: {err}",
    );
}

/// An LLM recognizer attached to no modality is refused at load: it
/// would never run, and read as configured.
#[test]
fn an_llm_recognizer_with_no_modality_is_refused() {
    let err = Deployment::from_toml_resolved(
        "[[recognizers.llm]]\nname = \"local\"\nkind = \"ollama\"\nmodel = \"llama3\"\nmodalities = []\n",
        |_| None,
    )
    .expect_err("must not load");
    assert_eq!(err.kind(), ErrorKind::Configuration);
    assert!(
        err.to_string().contains("`local`"),
        "names the recognizer: {err}"
    );
}

/// A rate-limited STT enricher loads, keeping both the backend's
/// own fields and the component's.
///
/// `Component` consumes `name` and `rate_limit` before the
/// flattened `SttBackend` deserializes the rest, and the backend
/// enum now denies unknown fields — so this pins that the two
/// halves still agree on the enricher side. Every other rate-limit
/// fixture is a recognizer, and the only STT assertion elsewhere is
/// that the lineup is *empty*.
#[test]
fn a_rate_limited_stt_enricher_loads() {
    let deployment = Deployment::from_toml_resolved(testdata!("stt_rate_limited.toml"), |_| None)
        .expect("loads");

    let component = &deployment.enrichers().stt[0];
    assert_eq!(component.name, "audio");

    let limit = component
        .rate_limit
        .expect("the component carries its limit");
    assert_eq!(limit.requests, 30);
    assert_eq!(limit.max_concurrent, Some(2));
    assert_eq!(
        limit.interval_seconds, 60,
        "an omitted interval still reads as per-minute",
    );
}
