//! Citizen advisory similarity: same unit, same category, within 2 calendar days.
//! Flag for review priority when 10 or more similar reports exist.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Similarity {
    pub unit_id: i64,
    pub category: String,
    /// Calendar day as days since 1970-01-01.
    pub day: i32,
}

/// Count how many existing reports are similar to the candidate.
/// Returns the count and whether the review-priority flag should be raised (>= 10).
pub fn similar_count_flags(candidate: &Similarity, existing: &[Similarity]) -> (usize, bool) {
    let count = existing
        .iter()
        .filter(|e| {
            e.unit_id == candidate.unit_id
                && e.category == candidate.category
                && (e.day - candidate.day).abs() <= 2
        })
        .count();
    (count, count >= 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_vs_ten() {
        let cand = Similarity {
            unit_id: 1,
            category: "waterlogging".into(),
            day: 100,
        };
        let mut existing = Vec::new();
        for i in 0..9 {
            existing.push(Similarity {
                unit_id: 1,
                category: "waterlogging".into(),
                day: 100 + i % 3 - 1, // within ±2
            });
        }
        let (c, flag) = similar_count_flags(&cand, &existing);
        assert_eq!(c, 9);
        assert!(!flag);

        existing.push(Similarity {
            unit_id: 1,
            category: "waterlogging".into(),
            day: 101,
        });
        let (c, flag) = similar_count_flags(&cand, &existing);
        assert_eq!(c, 10);
        assert!(flag);
    }

    #[test]
    fn different_unit_or_category_ignored() {
        let cand = Similarity {
            unit_id: 1,
            category: "a".into(),
            day: 50,
        };
        let existing = vec![
            Similarity {
                unit_id: 2,
                category: "a".into(),
                day: 50,
            },
            Similarity {
                unit_id: 1,
                category: "b".into(),
                day: 50,
            },
            Similarity {
                unit_id: 1,
                category: "a".into(),
                day: 60,
            }, // >2 days
        ];
        let (c, flag) = similar_count_flags(&cand, &existing);
        assert_eq!(c, 0);
        assert!(!flag);
    }
}
