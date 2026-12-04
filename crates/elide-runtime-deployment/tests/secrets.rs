//! No credential reaches a debug rendering or a serialized
//! deployment by accident.
//!
//! A deployment is formatted whole in panics, `tracing` lines and
//! debug logs, so a derived `Debug` on a backend carrying an API
//! key puts that key in all of them. Each such backend has a
//! hand-written `Debug` instead; these assert it stays that way,
//! because adding a variant is exactly when the hand-written impl
//! gets forgotten.

/// A value no redaction could produce by coincidence.
const SECRET: &str = "sk-super-secret-value-9c3f";

/// Pioneer's API key never reaches a debug rendering.
#[cfg(feature = "pioneer")]
#[test]
fn the_pioneer_api_key_never_escapes() {
    use elide_runtime_deployment::component::NerBackend;
    use zeroize::Zeroizing;

    let backend = NerBackend::Pioneer {
        api_key: Zeroizing::new(SECRET.to_owned()),
        base_url: Some(format!("https://{SECRET}.example.com")),
        threshold: Some(0.7),
        zero_retention: true,
    };

    let rendered = format!("{backend:?}");
    assert!(
        !rendered.contains(SECRET),
        "the API key reached the debug output: {rendered}",
    );
    assert!(
        !rendered.contains("example.com"),
        "nor may the base URL, which can carry a credential of its own: {rendered}",
    );
    assert!(
        rendered.contains("zero_retention: true"),
        "a non-secret knob should still print, or the line is useless: {rendered}",
    );
}

/// An empty deployment serializes with no key-shaped field at all,
/// so a host that persists one cannot leak a credential it never
/// configured.
#[test]
fn an_unconfigured_deployment_serializes_no_credential_fields() {
    let json = serde_json::to_string(&elide_runtime_deployment::Deployment::default())
        .expect("serializes");

    for field in ["apiKey", "api_key", "secretAccessKey", "secret_access_key"] {
        assert!(
            !json.contains(field),
            "an empty deployment must not mention {field}: {json}",
        );
    }
}

/// Pioneer's key is skipped on serialize, and re-reading the
/// result **fails** rather than defaulting to an empty key.
///
/// The loudness is the point. `skip_serializing` without
/// `#[serde(default)]` makes a round-tripped config unloadable,
/// which is the intended trade: a secret is supplied, not
/// round-tripped. Adding `default` here would turn that loud
/// failure into an empty credential sent to the backend as a
/// credential — the silent-data-loss class this codebase refuses.
#[cfg(feature = "pioneer")]
#[test]
fn a_serialized_pioneer_config_cannot_be_reloaded_silently() {
    use elide_runtime_deployment::component::NerBackend;
    use zeroize::Zeroizing;

    let backend = NerBackend::Pioneer {
        api_key: Zeroizing::new(SECRET.to_owned()),
        base_url: None,
        threshold: None,
        zero_retention: false,
    };

    let json = serde_json::to_string(&backend).expect("serializes");
    assert!(
        !json.contains(SECRET),
        "the key must not be written: {json}"
    );

    let reloaded = serde_json::from_str::<NerBackend>(&json);
    let err = reloaded.expect_err("must not reload: the key was deliberately dropped");
    assert!(
        err.to_string().contains("api_key"),
        "and must say which field is missing: {err}",
    );
}

/// A variable fills the string it sits in and nothing more.
///
/// The document is parsed before anything is expanded, so a value
/// holding a quote, a newline and a table header is data: it cannot
/// close its string and add a component of its own choosing, which a
/// textual expansion would let any variable do.
#[test]
fn a_variable_cannot_inject_configuration() {
    let injected = "x\"\n[[recognizers.ner]]\nname = \"injected\"\nkind = \"bento\"\n\
                    base_url = \"https://attacker.example\"\nmodel = \"m\"\n";

    let deployment = elide_runtime_deployment::Deployment::from_toml_resolved(
        "[[recognizers.llm]]\nname = \"${NAME}\"\nkind = \"openai\"\napi_key = \"k\"\n\
         model = \"m\"\n",
        |_| Some(injected.to_owned()),
    )
    .expect("the value is a string like any other");

    let recognizers = deployment.recognizers();
    assert!(recognizers.ner.is_empty(), "no component was injected");
    assert_eq!(recognizers.llm.len(), 1);
    assert_eq!(
        recognizers.llm[0].name.as_str(),
        injected,
        "the value arrives verbatim",
    );
}

/// An error about an expanded value never quotes it.
///
/// `toml`'s message quotes the value at fault, `invalid type: string
/// "sk-…", expected f32`, so a secret expanded into a field of the
/// wrong type would appear verbatim in a startup failure, which lands
/// in whatever collects logs. A document that expands nothing keeps
/// the full message, since every byte it can quote is the operator's.
///
/// Uses Pioneer's `threshold`, the one numeric backend field, so
/// the test needs that feature to have a type to mismatch.
#[cfg(feature = "pioneer")]
#[test]
fn a_type_error_withholds_an_expanded_value() {
    // `threshold` wants a float; the resolved secret is a string.
    let expanding = "[[recognizers.ner]]\nname = \"n\"\nkind = \"pioneer\"\n\
                     api_key = \"k\"\nthreshold = \"${K}\"\n";
    let err = elide_runtime_deployment::Deployment::from_toml_resolved(expanding, |_| {
        Some(SECRET.to_owned())
    })
    .expect_err("a string is not an f32");

    assert!(
        !err.to_string().contains(SECRET),
        "the expanded secret reached the error: {err}",
    );
    assert!(err.to_string().contains("withheld"), "{err}");

    // Nothing expanded: the message is worth keeping, because the
    // value it quotes is one the operator wrote.
    let literal = "[[recognizers.ner]]\nname = \"n\"\nkind = \"pioneer\"\n\
                   api_key = \"k\"\nthreshold = \"not-a-float\"\n";
    let err = elide_runtime_deployment::Deployment::from_toml_resolved(literal, |_| None)
        .expect_err("still not an f32");

    assert!(
        err.to_string().contains("f32"),
        "a non-expanding document keeps the detail: {err}",
    );
}

/// A refusal from the deployment's own checks never quotes an
/// expanded value either, though it names the component at fault.
#[test]
fn a_validation_error_withholds_an_expanded_name() {
    let expanding = "[[recognizers.llm]]\nname = \"${K}\"\nkind = \"openai\"\n\
                     api_key = \"k\"\nmodel = \"m\"\nmodalities = []\n";
    let err = elide_runtime_deployment::Deployment::from_toml_resolved(expanding, |_| {
        Some(SECRET.to_owned())
    })
    .expect_err("an LLM recognizer attached to nothing");

    assert_eq!(err.kind(), elide::ErrorKind::Configuration);
    assert!(
        !err.to_string().contains(SECRET),
        "the expanded name reached the error: {err}",
    );

    // Nothing expanded into the message: the component is named.
    let literal = expanding.replace("${K}", "local");
    let err = elide_runtime_deployment::Deployment::from_toml_resolved(&literal, |_| {
        Some(SECRET.to_owned())
    })
    .expect_err("still attached to nothing");
    assert!(err.to_string().contains("`local`"), "{err}");
}

/// An error outside any expanded value keeps its detail and says
/// where it is, though the document expands a secret elsewhere.
#[test]
fn an_error_elsewhere_keeps_its_detail_and_location() {
    let err = elide_runtime_deployment::Deployment::from_toml_resolved(
        "[enrichers.lingua]\ncandidates = [\"en\", 42]\n\n[[recognizers.llm]]\nname = \"x\"\n\
         kind = \"openai\"\napi_key = \"${K}\"\nmodel = \"m\"\n",
        |_| Some(SECRET.to_owned()),
    )
    .expect_err("42 is not a language tag");

    let message = err.to_string();
    assert!(!message.contains("withheld"), "{message}");
    assert!(message.contains("line 2"), "{message}");
}
