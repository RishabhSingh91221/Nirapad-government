//! Server-side string catalogue. Uses the same files as the web and mobile apps
//! (`i18n/en.json`, `i18n/hi.json`), so the strings are one set. English falls back.

use std::collections::BTreeMap;

const EN: &str = include_str!("../../../i18n/en.json");
const HI: &str = include_str!("../../../i18n/hi.json");

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum I18nError {
    #[error("catalogue is not a flat JSON object of strings")]
    Malformed,
    #[error("catalogues differ: {0}")]
    Parity(String),
}

pub type Catalogue = BTreeMap<String, String>;

pub fn parse(json: &str) -> Result<Catalogue, I18nError> {
    serde_json::from_str::<Catalogue>(json).map_err(|_| I18nError::Malformed)
}

/// Both catalogues, parsed. Fails if either is malformed.
pub fn load() -> Result<(Catalogue, Catalogue), I18nError> {
    Ok((parse(EN)?, parse(HI)?))
}

/// Keys present in one catalogue but not the other. Empty means parity holds.
pub fn parity_gaps(en: &Catalogue, hi: &Catalogue) -> Vec<String> {
    let mut gaps: Vec<String> = en
        .keys()
        .filter(|k| !hi.contains_key(*k))
        .map(|k| format!("hi missing {k}"))
        .collect();
    gaps.extend(
        hi.keys()
            .filter(|k| !en.contains_key(*k))
            .map(|k| format!("en missing {k}")),
    );
    gaps
}

/// Translate `key` for `lang` ("hi" or anything else). Unknown keys return the key itself.
pub fn t(en: &Catalogue, hi: &Catalogue, lang: &str, key: &str) -> String {
    let primary = if lang == "hi" { hi } else { en };
    primary
        .get(key)
        .or_else(|| en.get(key))
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogues_are_in_parity() {
        let (en, hi) = load().unwrap();
        assert!(
            parity_gaps(&en, &hi).is_empty(),
            "{:?}",
            parity_gaps(&en, &hi)
        );
    }

    #[test]
    fn lookup_falls_back_to_english() {
        let (en, mut hi) = load().unwrap();
        hi.remove("app.name");
        assert_eq!(t(&en, &hi, "hi", "app.name"), "NIRAPAD");
        assert_eq!(t(&en, &hi, "hi", "no.such.key"), "no.such.key");
    }

    #[test]
    fn parity_detects_a_gap() {
        let (en, mut hi) = load().unwrap();
        hi.insert("extra.key".into(), "x".into());
        assert_eq!(
            parity_gaps(&en, &hi),
            vec!["en missing extra.key".to_string()]
        );
    }
}
