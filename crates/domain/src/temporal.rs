//! Temporal reference rules (v8 shared services). Pure, UTC seconds throughout.
//!
//! Two times are kept apart:
//! - valid time: the period a fact describes (`ValidWindow`, half-open `[from, to)`);
//! - transaction time: when the system learned it (`ingested_at`), so a question can be asked
//!   as the system knew it at some cutoff.
//!
//! Zones are fixed offsets. Only zones listed in `KNOWN_ZONES` are accepted. A zone with daylight
//! saving is not in the table on purpose: its offset changes during the year, and guessing one
//! would put observations in the wrong hour. Such zones are added only with an explicit,
//! per-instant offset from the source.

use thiserror::Error;

/// Zone name and fixed offset from UTC in minutes. None of these observe daylight saving.
pub const KNOWN_ZONES: &[(&str, i32)] = &[
    ("UTC", 0),
    ("Asia/Kolkata", 330),
    ("Asia/Dhaka", 360),
    ("Asia/Kathmandu", 345),
    ("Asia/Colombo", 330),
];

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TemporalError {
    #[error("valid window ends at or before it starts")]
    EmptyWindow,
    #[error("zone is not a known fixed-offset zone")]
    UnknownZone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ValidWindow {
    pub from_utc: i64,
    /// Exclusive. `None` means open-ended.
    pub to_utc: Option<i64>,
}

pub fn zone_offset_minutes(zone: &str) -> Result<i32, TemporalError> {
    KNOWN_ZONES
        .iter()
        .find(|(name, _)| *name == zone)
        .map(|(_, off)| *off)
        .ok_or(TemporalError::UnknownZone)
}

pub fn valid_window(from_utc: i64, to_utc: Option<i64>) -> Result<ValidWindow, TemporalError> {
    if to_utc.is_some_and(|to| to <= from_utc) {
        return Err(TemporalError::EmptyWindow);
    }
    Ok(ValidWindow { from_utc, to_utc })
}

/// Convert a wall-clock time written in a known zone to UTC seconds.
pub fn local_to_utc(local_secs: i64, zone: &str) -> Result<i64, TemporalError> {
    let offset = zone_offset_minutes(zone)?;
    Ok(local_secs - i64::from(offset) * 60)
}

pub fn valid_at(window: &ValidWindow, t_utc: i64) -> bool {
    if t_utc < window.from_utc {
        return false;
    }
    match window.to_utc {
        None => true,
        Some(to) => t_utc < to,
    }
}

/// A record is known at `cutoff` if the system had ingested it by then.
pub fn known_as_of(ingested_at: i64, cutoff: i64) -> bool {
    ingested_at <= cutoff
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_zone_offsets() {
        assert_eq!(zone_offset_minutes("Asia/Kolkata"), Ok(330));
        assert_eq!(zone_offset_minutes("UTC"), Ok(0));
        assert_eq!(
            zone_offset_minutes("Europe/London"),
            Err(TemporalError::UnknownZone),
            "zones with daylight saving are not guessed"
        );
    }

    #[test]
    fn kolkata_wall_clock_is_five_and_a_half_hours_ahead_of_utc() {
        let local = 1_798_070_400_i64; // any sample wall-clock value
        let utc = local_to_utc(local, "Asia/Kolkata").expect("zone");
        assert_eq!(local - utc, 330 * 60);
    }

    #[test]
    fn window_must_not_be_empty() {
        assert_eq!(valid_window(10, Some(10)), Err(TemporalError::EmptyWindow));
        assert_eq!(valid_window(10, Some(9)), Err(TemporalError::EmptyWindow));
        assert!(valid_window(10, None).is_ok());
    }

    #[test]
    fn half_open_validity() {
        let w = valid_window(100, Some(200)).expect("window");
        assert!(valid_at(&w, 100));
        assert!(!valid_at(&w, 200), "end is exclusive");
        assert!(!valid_at(&w, 99));
        let open = valid_window(100, None).expect("window");
        assert!(valid_at(&open, i64::MAX));
    }

    #[test]
    fn transaction_time_cutoff() {
        assert!(known_as_of(500, 500));
        assert!(!known_as_of(501, 500), "a later ingest is not visible");
    }
}
