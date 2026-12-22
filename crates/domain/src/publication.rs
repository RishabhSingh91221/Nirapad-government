//! PRATIVEDAN small-cell suppression with complementary suppression (spec 11.3).
//!
//! Primary suppression hides every cell whose count is below the threshold. A single hidden cell
//! is not safe when the table total is published: the total minus the visible cells gives its
//! value. So when exactly one cell is primary-suppressed and a total is published, the smallest
//! visible cell is hidden too (complementary suppression). Then the hidden values can only be
//! known as a sum, and that sum cannot be split between the two cells from the published data.
//!
//! Pure: no I/O, no clock. The caller passes the total, which must equal the sum of all cells.

/// Why a cell was hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// Count below the threshold.
    Primary,
    /// Hidden only so that a primary-suppressed cell cannot be derived from the total.
    Complementary,
}

/// One cell in the published table. `value` is `None` when the cell is hidden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub name: String,
    pub value: Option<u64>,
    pub reason: Option<Reason>,
}

/// The table after suppression, with the counts needed for the publication record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub cells: Vec<Cell>,
    pub primary: usize,
    pub complementary: usize,
    /// The aggregate may be published only when it cannot reconstruct one hidden cell.
    pub published_total: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuppressionError {
    TotalOverflow,
    TotalMismatch,
}

/// Applies primary and complementary suppression. `cells` keeps its order.
///
/// A supplied total is checked against the cells. If exactly one cell is hidden and no visible
/// cell is available for complementary suppression, the total is withheld as well.
pub fn suppress(
    cells: &[(String, u64)],
    min: u64,
    total: Option<u64>,
) -> Result<Outcome, SuppressionError> {
    if let Some(total) = total {
        let calculated = cells.iter().try_fold(0_u64, |sum, (_, value)| {
            sum.checked_add(*value)
                .ok_or(SuppressionError::TotalOverflow)
        })?;
        if total != calculated {
            return Err(SuppressionError::TotalMismatch);
        }
    }

    let mut out: Vec<Cell> = cells
        .iter()
        .map(|(name, n)| {
            if *n < min {
                Cell {
                    name: name.clone(),
                    value: None,
                    reason: Some(Reason::Primary),
                }
            } else {
                Cell {
                    name: name.clone(),
                    value: Some(*n),
                    reason: None,
                }
            }
        })
        .collect();
    let primary = out
        .iter()
        .filter(|c| c.reason == Some(Reason::Primary))
        .count();
    let mut complementary = 0;
    let mut published_total = total;
    if total.is_some() && primary == 1 {
        // The smallest visible cell; on a tie, the first one in table order.
        let pick = out
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.value.map(|v| (i, v)))
            .min_by_key(|(_, v)| *v)
            .map(|(i, _)| i);
        if let Some(i) = pick {
            out[i].value = None;
            out[i].reason = Some(Reason::Complementary);
            complementary = 1;
        } else {
            published_total = None;
        }
    }
    Ok(Outcome {
        cells: out,
        primary,
        complementary,
        published_total,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cells(v: &[(&str, u64)]) -> Vec<(String, u64)> {
        v.iter().map(|(n, c)| (n.to_string(), *c)).collect()
    }

    fn hidden(o: &Outcome) -> Vec<&str> {
        o.cells
            .iter()
            .filter(|c| c.value.is_none())
            .map(|c| c.name.as_str())
            .collect()
    }

    #[test]
    fn cells_below_the_threshold_are_hidden() {
        let o = suppress(&cells(&[("A", 3), ("B", 12), ("C", 20), ("D", 9)]), 5, None).unwrap();
        assert_eq!(o.primary, 1);
        assert_eq!(o.published_total, None);
        assert_eq!(
            o.complementary, 0,
            "no total published, so nothing to protect"
        );
        assert_eq!(hidden(&o), vec!["A"]);
    }

    #[test]
    fn a_single_hidden_cell_gets_a_complement_when_the_total_is_published() {
        let o = suppress(&cells(&[("A", 3), ("B", 12), ("C", 20)]), 5, Some(35)).unwrap();
        assert_eq!(o.primary, 1);
        assert_eq!(o.complementary, 1);
        assert_eq!(o.published_total, Some(35));
        // B is the smallest visible cell, so it is hidden with A.
        assert_eq!(hidden(&o), vec!["A", "B"]);
        assert_eq!(o.cells[1].reason, Some(Reason::Complementary));
        assert_eq!(o.cells[2].value, Some(20), "the largest cell stays visible");
    }

    #[test]
    fn subtraction_from_the_total_does_not_isolate_the_hidden_value() {
        // With one hidden cell, total minus visible cells would give its value (3).
        // After complementary suppression the attacker only learns A + B = 15.
        let o = suppress(&cells(&[("A", 3), ("B", 12), ("C", 20)]), 5, Some(35)).unwrap();
        let visible: u64 = o.cells.iter().filter_map(|c| c.value).sum();
        assert_eq!(35 - visible, 15);
        assert_eq!(hidden(&o).len(), 2);
    }

    #[test]
    fn two_hidden_cells_need_no_complement() {
        let o = suppress(&cells(&[("A", 3), ("B", 1), ("C", 20)]), 5, Some(24)).unwrap();
        assert_eq!(o.primary, 2);
        assert_eq!(o.complementary, 0);
        assert_eq!(o.published_total, Some(24));
        assert_eq!(hidden(&o), vec!["A", "B"]);
    }

    #[test]
    fn a_two_cell_table_with_one_hidden_hides_both() {
        let o = suppress(&cells(&[("A", 3), ("B", 12)]), 5, Some(15)).unwrap();
        assert_eq!(o.complementary, 1);
        assert_eq!(o.published_total, Some(15));
        assert!(o.cells.iter().all(|c| c.value.is_none()));
    }

    #[test]
    fn a_single_small_cell_withholds_the_total_when_no_complement_exists() {
        let o = suppress(&cells(&[("A", 3)]), 5, Some(3)).unwrap();
        assert_eq!(o.primary, 1);
        assert_eq!(o.complementary, 0);
        assert_eq!(o.published_total, None);
        assert_eq!(hidden(&o), vec!["A"]);
    }

    #[test]
    fn supplied_total_must_match_the_cells() {
        assert_eq!(
            suppress(&cells(&[("A", 3), ("B", 12)]), 5, Some(14)),
            Err(SuppressionError::TotalMismatch)
        );
    }

    #[test]
    fn total_summing_rejects_overflow() {
        assert_eq!(
            suppress(&cells(&[("A", u64::MAX), ("B", 1)]), 5, Some(0)),
            Err(SuppressionError::TotalOverflow)
        );
    }

    #[test]
    fn a_zero_threshold_hides_nothing() {
        let o = suppress(&cells(&[("A", 0), ("B", 1)]), 0, Some(1)).unwrap();
        assert_eq!(o.primary, 0);
        assert_eq!(o.complementary, 0);
        assert_eq!(o.published_total, Some(1));
        assert!(o.cells.iter().all(|c| c.value.is_some()));
    }

    #[test]
    fn ties_pick_the_first_visible_cell_in_table_order() {
        let o = suppress(&cells(&[("A", 2), ("B", 10), ("C", 10)]), 5, Some(22)).unwrap();
        assert_eq!(hidden(&o), vec!["A", "B"]);
    }
}

/// Where a publication is in its approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublicationStatus {
    Draft,
    Published,
}

/// Why a publish is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishRefusal {
    /// The approver is the account that created the publication (two-person rule).
    CreatorCannotPublish,
    /// Only a draft can be published, and only once.
    NotDraft,
}

/// Two-person publication rule (reply 6, item 1). A publication moves from draft to published
/// only when the approver is a different account from its creator and it is still a draft.
/// Pure: the caller supplies the accounts and the current status.
pub fn check_publish(
    creator: i64,
    approver: i64,
    status: PublicationStatus,
) -> Result<(), PublishRefusal> {
    if approver == creator {
        return Err(PublishRefusal::CreatorCannotPublish);
    }
    match status {
        PublicationStatus::Draft => Ok(()),
        PublicationStatus::Published => Err(PublishRefusal::NotDraft),
    }
}

#[cfg(test)]
mod approval_tests {
    use super::*;

    #[test]
    fn a_second_account_may_publish_a_draft() {
        assert_eq!(check_publish(1, 2, PublicationStatus::Draft), Ok(()));
    }

    #[test]
    fn the_creator_cannot_publish_their_own_draft() {
        assert_eq!(
            check_publish(7, 7, PublicationStatus::Draft),
            Err(PublishRefusal::CreatorCannotPublish)
        );
    }

    #[test]
    fn a_published_publication_cannot_be_published_again() {
        assert_eq!(
            check_publish(1, 2, PublicationStatus::Published),
            Err(PublishRefusal::NotDraft)
        );
    }

    #[test]
    fn the_creator_check_comes_first_so_a_published_self_approval_reports_creator() {
        assert_eq!(
            check_publish(3, 3, PublicationStatus::Published),
            Err(PublishRefusal::CreatorCannotPublish)
        );
    }
}
