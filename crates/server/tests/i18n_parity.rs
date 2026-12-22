//! i18n parity: every key in the English catalogue exists in the Hindi catalogue and the reverse.
//! Covers the server catalogue (`i18n/`) and the Control Centre catalogue. Runs in the Rust suite
//! so parity is enforced by `cargo test`, not only by tools/check-i18n.

use std::collections::BTreeSet;

fn keys(label: &str, raw: &str) -> BTreeSet<String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).unwrap_or_else(|e| panic!("{label} is not valid JSON: {e}"));
    let object = value
        .as_object()
        .unwrap_or_else(|| panic!("{label} must be a JSON object"));
    for (key, val) in object {
        assert!(val.is_string(), "{label}: value for {key} must be a string");
    }
    object.keys().cloned().collect()
}

fn assert_parity(pair: &str, en_raw: &str, hi_raw: &str) {
    let en = keys(&format!("{pair} en"), en_raw);
    let hi = keys(&format!("{pair} hi"), hi_raw);
    let only_en: Vec<_> = en.difference(&hi).collect();
    let only_hi: Vec<_> = hi.difference(&en).collect();
    assert!(
        only_en.is_empty() && only_hi.is_empty(),
        "{pair}: keys only in en {only_en:?}, only in hi {only_hi:?}"
    );
    assert!(!en.is_empty(), "{pair}: catalogue is empty");
}

#[test]
fn server_catalogue_keys_match_in_both_directions() {
    assert_parity(
        "i18n",
        include_str!("../../../i18n/en.json"),
        include_str!("../../../i18n/hi.json"),
    );
}

#[test]
fn control_centre_catalogue_keys_match_in_both_directions() {
    assert_parity(
        "control-centre",
        include_str!("../../../web/control-centre/src/i18n/en.json"),
        include_str!("../../../web/control-centre/src/i18n/hi.json"),
    );
}

#[test]
fn parity_check_detects_a_missing_hindi_key() {
    let en = r#"{"a": "x", "b": "y"}"#;
    let hi = r#"{"a": "क"}"#;
    let result = std::panic::catch_unwind(|| assert_parity("probe", en, hi));
    assert!(
        result.is_err(),
        "a missing Hindi key must fail the parity check"
    );
}
