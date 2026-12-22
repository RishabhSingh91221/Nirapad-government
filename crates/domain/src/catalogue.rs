//! Catalogue search (v8 shared services). Pure, deterministic ranking.
//!
//! A query matches an entry only when every query token matches something in the entry: its
//! code, label or tags. Exact matches outrank prefix matches. Ties break on code, so the same
//! query over the same catalogue always returns the same order.

use thiserror::Error;

pub const MAX_LIMIT: usize = 50;
pub const MAX_QUERY_CHARS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Dataset,
    Term,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub code: String,
    pub label: String,
    pub kind: EntryKind,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub code: String,
    pub label: String,
    pub kind: EntryKind,
    pub score: u32,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CatalogueError {
    #[error("query has no searchable words")]
    EmptyQuery,
    #[error("query is longer than 200 characters")]
    QueryTooLong,
}

/// Lowercase words split on anything that is not a letter or digit (so `_` splits too).
pub fn tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Best score of one query token against one field's tokens: 4 exact code, 3 code prefix,
/// 2 label, 1 tag. Zero when nothing matches.
fn field_score(query: &str, field: &[String], exact: u32, prefix: u32) -> u32 {
    if field.iter().any(|t| t == query) {
        exact
    } else if field.iter().any(|t| t.starts_with(query)) {
        prefix
    } else {
        0
    }
}

pub fn search(entries: &[Entry], query: &str, limit: usize) -> Result<Vec<Hit>, CatalogueError> {
    if query.chars().count() > MAX_QUERY_CHARS {
        return Err(CatalogueError::QueryTooLong);
    }
    let q = tokens(query);
    if q.is_empty() {
        return Err(CatalogueError::EmptyQuery);
    }
    let limit = limit.clamp(1, MAX_LIMIT);

    let mut hits = Vec::new();
    for e in entries {
        let code_t = tokens(&e.code);
        let label_t = tokens(&e.label);
        let tag_t: Vec<String> = e.tags.iter().flat_map(|t| tokens(t)).collect();
        let mut score: u32 = 0;
        let mut all_matched = true;
        for word in &q {
            let best = [
                field_score(word, &code_t, 4, 3),
                field_score(word, &label_t, 2, 2),
                field_score(word, &tag_t, 1, 1),
            ]
            .into_iter()
            .max()
            .unwrap_or(0);
            if best == 0 {
                all_matched = false;
                break;
            }
            score += best;
        }
        if all_matched {
            hits.push(Hit {
                code: e.code.clone(),
                label: e.label.clone(),
                kind: e.kind,
                score,
            });
        }
    }
    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.code.cmp(&b.code)));
    hits.truncate(limit);
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(code: &str, label: &str, tags: &[&str]) -> Entry {
        Entry {
            code: code.to_string(),
            label: label.to_string(),
            kind: EntryKind::Dataset,
            tags: tags.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn catalogue() -> Vec<Entry> {
        vec![
            e(
                "water_level_readings",
                "River water level readings",
                &["hydrology"],
            ),
            e(
                "rainfall_daily",
                "Daily rainfall",
                &["hydrology", "weather"],
            ),
            e("shelter_capacity", "Relief shelter capacity", &[]),
        ]
    }

    #[test]
    fn every_word_must_match() {
        let hits = search(&catalogue(), "water rainfall", 10).expect("query");
        assert!(hits.is_empty());
    }

    #[test]
    fn exact_code_outranks_label_and_prefix() {
        let hits = search(&catalogue(), "water", 10).expect("query");
        assert_eq!(hits[0].code, "water_level_readings");
        let hits = search(&catalogue(), "rain", 10).expect("query");
        assert_eq!(hits[0].code, "rainfall_daily");
    }

    #[test]
    fn tags_are_searched_and_ties_break_on_code() {
        let hits = search(&catalogue(), "hydrology", 10).expect("query");
        let codes: Vec<&str> = hits.iter().map(|h| h.code.as_str()).collect();
        assert_eq!(codes, vec!["rainfall_daily", "water_level_readings"]);
    }

    #[test]
    fn query_rules() {
        assert_eq!(
            search(&catalogue(), "  ,, ", 10),
            Err(CatalogueError::EmptyQuery)
        );
        let long = "a".repeat(201);
        assert_eq!(
            search(&catalogue(), &long, 10),
            Err(CatalogueError::QueryTooLong)
        );
        let hits = search(&catalogue(), "a", 0).expect("query");
        assert!(hits.len() <= 1, "limit clamps to at least one");
    }

    #[test]
    fn results_are_deterministic() {
        let a = search(&catalogue(), "level", 10).expect("query");
        let b = search(&catalogue(), "level", 10).expect("query");
        assert_eq!(a, b);
    }
}
