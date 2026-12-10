use chrono::{DateTime, TimeZone, Utc};

/// Why a time outside the job table's years is refused.
pub(crate) const OUTSIDE_SUPPORTED_YEARS: &str = "outside the years 2000 to 2200";

/// Whether `due` lies in the years the job table holds: 2000 up to, not including, 2200.
pub(crate) fn in_supported_years(due: DateTime<Utc>) -> bool {
    let earliest = Utc.with_ymd_and_hms(2000, 1, 1, 0, 0, 0).single();
    let latest = Utc.with_ymd_and_hms(2200, 1, 1, 0, 0, 0).single();
    matches!((earliest, latest), (Some(earliest), Some(latest)) if due >= earliest && due < latest)
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;

    fn at(year: i32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(year, 1, 1, 0, 0, 0)
            .single()
            .expect("an instant")
    }

    #[test]
    fn the_first_instant_of_2000_is_held_and_the_one_before_is_not() {
        assert!(in_supported_years(at(2000)));
        assert!(!in_supported_years(at(2000) - TimeDelta::nanoseconds(1)));
    }

    #[test]
    fn the_first_instant_of_2200_is_not_held_and_the_one_before_is() {
        assert!(!in_supported_years(at(2200)));
        assert!(in_supported_years(at(2200) - TimeDelta::nanoseconds(1)));
    }
}
