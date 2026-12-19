//! One reader per shipped language, and one in a language ICU carries nothing for: what each
//! reads for the same instant, the same phrases and the same amounts.

use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use fundamental_core::money::{Denomination, Money};
use fundamental_i18n::{
    DateStyle, DateTimeFormatter, MoneyFormatter, MoneyStyle, RelativeUnit, TimeStyle, Tz,
};

struct Golden {
    tag: &'static str,
    date: &'static str,
    time: &'static str,
    after_tomorrow: &'static str,
    three_days_ago: &'static str,
    saturday: &'static str,
    amount: &'static str,
    debt: &'static str,
}

const GOLDENS: [Golden; 4] = [
    Golden {
        tag: "en-GB",
        date: "Thursday, 8 October 2026",
        time: "14:05:00 CEST",
        after_tomorrow: "in 2 days",
        three_days_ago: "3 days ago",
        saturday: "in 2 days",
        amount: "€2,500.00",
        debt: "-€1.70",
    },
    Golden {
        tag: "nl-NL",
        date: "donderdag 8 oktober 2026",
        time: "14:05:00 CEST",
        after_tomorrow: "overmorgen",
        three_days_ago: "3 dagen geleden",
        saturday: "overmorgen",
        amount: "€\u{a0}2.500,00",
        debt: "€\u{a0}-1,70",
    },
    Golden {
        tag: "es-ES",
        date: "jueves, 8 de octubre de 2026",
        time: "14:05:00 CEST",
        after_tomorrow: "pasado mañana",
        three_days_ago: "hace 3 días",
        saturday: "pasado mañana",
        amount: "2500,00\u{a0}€",
        debt: "-1,70\u{a0}€",
    },
    Golden {
        tag: "tlh",
        date: "2026-10-08",
        time: "14:05:00+02:00",
        after_tomorrow: "P2D",
        three_days_ago: "-P3D",
        saturday: "2026-10-10",
        amount: "EUR 2500.00",
        debt: "EUR -1.70",
    },
];

fn thursday() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 10, 8, 12, 5, 0)
        .single()
        .expect("valid instant")
}

#[test]
fn every_shipped_language_reads_as_cldr_writes_it() {
    let amsterdam: Tz = "Europe/Amsterdam".parse().expect("zone");
    for golden in GOLDENS {
        let locale = golden.tag.parse().expect("locale");
        let dates = DateTimeFormatter::new(&locale, amsterdam);
        let money = MoneyFormatter::new(&locale);
        let tag = golden.tag;
        assert_eq!(
            dates.date(thursday(), DateStyle::Full),
            golden.date,
            "{tag}"
        );
        assert_eq!(
            dates.time(thursday(), TimeStyle::Long),
            golden.time,
            "{tag}"
        );
        assert_eq!(
            dates.relative(2, RelativeUnit::Day),
            golden.after_tomorrow,
            "{tag}"
        );
        assert_eq!(
            dates.relative(-3, RelativeUnit::Day),
            golden.three_days_ago,
            "{tag}"
        );
        assert_eq!(
            dates.relative_days(thursday() + TimeDelta::days(2), thursday()),
            golden.saturday,
            "{tag}"
        );
        assert_eq!(
            money.format(
                Money::from_micros(2_500_000_000, Denomination::Eur),
                MoneyStyle::Exact
            ),
            golden.amount,
            "{tag}"
        );
        assert_eq!(
            money.format(
                Money::from_micros(-1_700_000, Denomination::Eur),
                MoneyStyle::Exact
            ),
            golden.debt,
            "{tag}"
        );
    }
}
