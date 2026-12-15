//! Certificates for the crate's tests.

use crate::Certificate;

/// A certificate withholding `findings` email addresses, one per page of a
/// paged document, under a cited rule.
pub(crate) fn certificate(findings: u32) -> Certificate {
    let sha = "0".repeat(64);
    let withheld: Vec<_> = (1..=findings)
        .map(|page| {
            serde_json::json!({
                "id": uuid::Uuid::now_v7(),
                "part": [],
                "page": page,
                "label": "email_address",
                "selection": {
                    "operator": { "name": "remove", "version": "1.0.0" },
                    "leak_profile": "irrecoverable",
                    "matched_by": "predicate",
                    "attribution": {
                        "kind": "cited",
                        "authority": "45 CFR",
                        "citation": "§164.514(b)(2)(i)(F)",
                    },
                },
                "leak_profile": "irrecoverable",
            })
        })
        .collect();
    serde_json::from_value(serde_json::json!({
        "document": { "name": "contract.pdf", "sealed": sha, "output": sha },
        "policies": [],
        "context": {},
        "redacted_by": "redactor@example.com",
        "issued_at": "2026-12-01T10:56:00Z",
        "report": { "id": uuid::Uuid::now_v7(), "digest": sha },
        "withheld": withheld,
        "disclosed": [],
        "decisions": [],
        "stripped": [],
    }))
    .expect("a well-formed certificate")
}

/// A certificate exercising every part of the page: one paged document with a
/// finding in an embedded part, findings withheld and left visible for each
/// reason, two reviewers (one keeping a hidden item), and hidden content
/// stripped, redacted, and kept.
pub(crate) fn every_section() -> Certificate {
    let selection = serde_json::json!({
        "operator": { "name": "keep", "version": "1.0.0" },
        "leak_profile": "exposed",
        "matched_by": "fallback",
        "attribution": { "kind": "freeform", "name": "public-figures" },
    });
    let finding = |part: serde_json::Value, label: &str| serde_json::json!({ "id": uuid::Uuid::now_v7(), "part": part, "page": 1, "label": label });
    let disclosed = |label: &str, why: serde_json::Value| {
        let mut entry = finding(serde_json::json!([]), label);
        entry["why"] = why;
        entry
    };
    let decision = |by: &str, at: &str| {
        serde_json::json!({
            "id": uuid::Uuid::now_v7(),
            "by": by,
            "kind": "suppress",
            "at": at,
        })
    };

    let mut value = serde_json::to_value(certificate(2)).expect("serializes");
    // Named as the request's catalog names them, but for `employee_id`,
    // a label no catalog named, which prints as its id.
    value["labels"] = serde_json::json!({
        "email_address": "email address",
        "person_name": "person name",
    });
    let document = &mut value;
    // A finding in an image embedded in the PDF: a part of the
    // same document, not another document.
    let mut embedded = finding(serde_json::json!(["attachment.png"]), "person_name");
    embedded["selection"] = document["withheld"][0]["selection"].clone();
    embedded["leak_profile"] = serde_json::json!("irrecoverable");
    document["withheld"]
        .as_array_mut()
        .expect("a list")
        .push(embedded);
    document["disclosed"] = serde_json::json!([
        disclosed("person_name", serde_json::json!({ "kind": "suppressed" })),
        disclosed(
            "person_name",
            serde_json::json!({ "kind": "kept", "selection": selection })
        ),
        disclosed("employee_id", serde_json::json!({ "kind": "unchosen" })),
    ]);
    // Hidden content flagged: a comment redacted, and a property nothing
    // marked for removal.
    let mut comment = finding(serde_json::json!([]), "communications_content");
    comment["class"] = serde_json::json!("comment");
    comment["selection"] = document["withheld"][0]["selection"].clone();
    comment["leak_profile"] = serde_json::json!("irrecoverable");
    document["withheld"]
        .as_array_mut()
        .expect("a list")
        .push(comment);
    let mut property = disclosed(
        "hidden:properties",
        serde_json::json!({ "kind": "kept", "selection": selection }),
    );
    property["class"] = serde_json::json!("properties");
    // And a property a reviewer kept, which suppresses it.
    let mut author = disclosed("person_name", serde_json::json!({ "kind": "suppressed" }));
    author["class"] = serde_json::json!("properties");
    let mut kept_author = decision("grace@example.com", "2026-12-01T09:30:00Z");
    kept_author["id"] = author["id"].clone();
    let disclosed = document["disclosed"].as_array_mut().expect("a list");
    disclosed.push(property);
    disclosed.push(author);
    document["decisions"] = serde_json::json!([
        decision("ada@example.com", "2026-12-01T09:00:00Z"),
        decision("ada@example.com", "2026-12-01T09:05:00Z"),
        kept_author,
    ]);
    // Redacted before the certificate was issued, as anonymize
    // finishes after the redaction it certifies.
    document["redacted_at"] = serde_json::json!("2026-12-01T10:40:00Z");
    document["stripped"] = serde_json::json!([
        { "category": "metadata", "class": "properties", "count": 1 },
        { "category": "collaboration", "class": "comment", "count": 3 },
    ]);
    serde_json::from_value(value).expect("a well-formed certificate")
}
