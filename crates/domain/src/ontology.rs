//! Metadata and ontology registry (v8 shared services). Pure rules.
//!
//! Terms form a tree. A term's parent must already exist when the term is added, so the graph
//! cannot contain a cycle. Required metadata fields are inherited from every ancestor.

use std::collections::{BTreeMap, BTreeSet};

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    pub code: String,
    pub label: String,
    pub parent: Option<String>,
    pub required_fields: Vec<String>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum OntologyError {
    #[error("term code must start with a letter and use lowercase letters, digits and underscore (2 to 64 characters)")]
    BadCode,
    #[error("label must not be empty and must be at most 200 characters")]
    BadLabel,
    #[error("required field names must be lowercase identifiers")]
    BadField,
    #[error("term already exists")]
    Duplicate,
    #[error("parent term does not exist")]
    UnknownParent,
    #[error("term does not exist")]
    UnknownTerm,
}

pub fn valid_code(code: &str) -> bool {
    let mut chars = code.chars();
    (2..=64).contains(&code.len())
        && chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && code
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

#[derive(Debug, Default, Clone)]
pub struct Ontology {
    terms: BTreeMap<String, Term>,
}

impl Ontology {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a term. The parent, if any, must already be present.
    pub fn add(&mut self, term: Term) -> Result<(), OntologyError> {
        if !valid_code(&term.code) {
            return Err(OntologyError::BadCode);
        }
        let label_len = term.label.trim().chars().count();
        if label_len == 0 || label_len > 200 {
            return Err(OntologyError::BadLabel);
        }
        if term.required_fields.iter().any(|f| !valid_code(f)) {
            return Err(OntologyError::BadField);
        }
        if self.terms.contains_key(&term.code) {
            return Err(OntologyError::Duplicate);
        }
        if let Some(parent) = &term.parent {
            if !self.terms.contains_key(parent) {
                return Err(OntologyError::UnknownParent);
            }
        }
        self.terms.insert(term.code.clone(), term);
        Ok(())
    }

    pub fn get(&self, code: &str) -> Option<&Term> {
        self.terms.get(code)
    }

    pub fn terms(&self) -> impl Iterator<Item = &Term> {
        self.terms.values()
    }

    /// Ancestors from nearest to root. The walk is bounded by the number of terms.
    pub fn ancestors(&self, code: &str) -> Result<Vec<String>, OntologyError> {
        let mut out = Vec::new();
        let mut cur = self.terms.get(code).ok_or(OntologyError::UnknownTerm)?;
        for _ in 0..self.terms.len() {
            match &cur.parent {
                None => break,
                Some(p) => {
                    out.push(p.clone());
                    cur = self.terms.get(p).ok_or(OntologyError::UnknownParent)?;
                }
            }
        }
        Ok(out)
    }

    /// Required fields for a term, including those inherited from ancestors, that are missing
    /// from `present`. Sorted and without duplicates.
    pub fn missing_fields(
        &self,
        code: &str,
        present: &BTreeSet<String>,
    ) -> Result<Vec<String>, OntologyError> {
        let mut required: BTreeSet<String> = BTreeSet::new();
        let own = self.terms.get(code).ok_or(OntologyError::UnknownTerm)?;
        required.extend(own.required_fields.iter().cloned());
        for anc in self.ancestors(code)? {
            if let Some(t) = self.terms.get(&anc) {
                required.extend(t.required_fields.iter().cloned());
            }
        }
        Ok(required
            .into_iter()
            .filter(|f| !present.contains(f))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(code: &str, parent: Option<&str>, fields: &[&str]) -> Term {
        Term {
            code: code.to_string(),
            label: format!("{code} label"),
            parent: parent.map(str::to_string),
            required_fields: fields.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn sample() -> Ontology {
        let mut o = Ontology::new();
        o.add(term("hydrology", None, &["unit_code"]))
            .expect("root");
        o.add(term("river_level", Some("hydrology"), &["datum"]))
            .expect("child");
        o.add(term("gauge_reading", Some("river_level"), &["observed_on"]))
            .expect("grandchild");
        o
    }

    #[test]
    fn parent_must_exist_so_no_cycle_is_possible() {
        let mut o = Ontology::new();
        assert_eq!(
            o.add(term("child", Some("missing"), &[])),
            Err(OntologyError::UnknownParent)
        );
    }

    #[test]
    fn duplicate_and_bad_codes_are_refused() {
        let mut o = sample();
        assert_eq!(
            o.add(term("hydrology", None, &[])),
            Err(OntologyError::Duplicate)
        );
        assert_eq!(o.add(term("River", None, &[])), Err(OntologyError::BadCode));
        assert_eq!(o.add(term("x", None, &[])), Err(OntologyError::BadCode));
    }

    #[test]
    fn ancestors_are_nearest_first() {
        let o = sample();
        assert_eq!(
            o.ancestors("gauge_reading").expect("term"),
            vec!["river_level", "hydrology"]
        );
    }

    #[test]
    fn required_fields_are_inherited() {
        let o = sample();
        let present: BTreeSet<String> = ["observed_on".to_string()].into_iter().collect();
        assert_eq!(
            o.missing_fields("gauge_reading", &present).expect("term"),
            vec!["datum".to_string(), "unit_code".to_string()]
        );
    }

    #[test]
    fn unknown_term_is_an_error() {
        let o = sample();
        assert_eq!(
            o.missing_fields("nope", &BTreeSet::new()),
            Err(OntologyError::UnknownTerm)
        );
    }
}
