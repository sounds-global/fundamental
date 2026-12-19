//! The messages an app is built from, and the languages its pages render in.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono_tz::Tz;
use fundamental_core::i18n::{Locale, negotiate_chain};
use fundamental_messages::Catalogs;
use tracing::{debug, info, instrument, warn};

use crate::DateTimeFormatter;

/// The compiled messages of an app and of the crates it is built from, and its source locale.
#[derive(Clone)]
pub struct Catalog {
    pub(crate) inner: Arc<CatalogInner>,
}

pub(crate) struct CatalogInner {
    pub(crate) source_locale: Locale,
    /// The MessageFormat 2 messages of the crates the app is built from.
    pub(crate) messages: Vec<&'static Catalogs>,
    /// The app's own MessageFormat 2 messages, which win over a crate's of the same id.
    pub(crate) own: Vec<&'static Catalogs>,
    /// Every language a page can render in.
    languages: HashSet<Locale>,
    /// One flag per locale, set the first time its relative phrases fall back to dates.
    relative_fallback_reported: HashMap<Locale, AtomicBool>,
}

impl Catalog {
    /// Starts building a catalog whose authoritative language is `source_locale`.
    pub fn builder(source_locale: Locale) -> CatalogBuilder {
        CatalogBuilder {
            source_locale,
            messages: Vec::new(),
            own: Vec::new(),
        }
    }

    /// The authoritative source locale, the bottom of every fallback chain.
    pub fn source_locale(&self) -> &Locale {
        &self.inner.source_locale
    }

    /// True when a page can render in `locale`: the source, or a language the registered messages speak.
    pub fn has_locale(&self, locale: &Locale) -> bool {
        self.inner.languages.contains(locale)
    }

    /// A [`DateTimeFormatter`] for `requested` on `zone`'s wall clock, in the page's language.
    ///
    /// A language without relative words still writes its dates in its own words; its relative
    /// phrases are written as dates (see [`DateTimeFormatter::relative_days`]), with a `warn!` once
    /// per locale.
    #[must_use]
    #[instrument(level = "trace", skip(self), fields(requested = %requested, zone = zone.name()))]
    #[expect(clippy::cognitive_complexity, reason = "readability baseline")]
    pub fn date_time_formatter(&self, requested: &Locale, zone: Tz) -> DateTimeFormatter {
        let (rendered, writes_in) = self.date_locale(requested);
        let formatter = DateTimeFormatter::new(writes_in, zone);
        debug!(requested = %requested, writes_in = %writes_in, zone = zone.name(), "negotiated date formatting locale");
        if !formatter.has_relative_words() {
            self.report_relative_fallback(rendered);
        }
        formatter
    }

    /// The catalog locale a page for `requested` renders in, and the locale its dates are written
    /// in: the reader's own when it names a region of that language.
    fn date_locale<'a>(&'a self, requested: &'a Locale) -> (&'a Locale, &'a Locale) {
        let source = self.source_locale();
        let rendered = negotiate_chain(requested, &[], source)
            .into_iter()
            .find(|locale| self.has_locale(locale))
            .and_then(|locale| self.inner.languages.get(&locale))
            .unwrap_or(source);
        // A bare language names no region, so the catalog's region stands: `en` on `en-GB` reads British.
        let writes_in =
            if requested.region().is_some() && requested.language() == rendered.language() {
                requested
            } else {
                rendered
            };
        (rendered, writes_in)
    }

    fn report_relative_fallback(&self, locale: &Locale) {
        let first = self
            .inner
            .relative_fallback_reported
            .get(locale)
            .is_some_and(|reported| !reported.swap(true, Ordering::Relaxed));
        if first {
            warn!(locale = %locale, "catalog locale has no relative-time words; writing dates in place of its relative phrases");
        }
    }
}

impl fmt::Debug for Catalog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut locales: Vec<String> = self.inner.languages.iter().map(Locale::to_string).collect();
        locales.sort();
        f.debug_struct("Catalog")
            .field("source_locale", &self.inner.source_locale.to_string())
            .field("locales", &locales)
            .finish()
    }
}

/// Assembles a [`Catalog`] from the app's messages and each crate's.
pub struct CatalogBuilder {
    source_locale: Locale,
    messages: Vec<&'static Catalogs>,
    own: Vec<&'static Catalogs>,
}

impl CatalogBuilder {
    /// Adds a crate's MessageFormat 2 messages (`m::CATALOGS`); between two crates the first added stands.
    pub fn with_messages(mut self, catalogs: &'static Catalogs) -> Self {
        self.messages.push(catalogs);
        self
    }

    /// Adds the app's own MessageFormat 2 messages (`crate::m::CATALOGS`), which win over any crate's.
    pub fn with_own_messages(mut self, catalogs: &'static Catalogs) -> Self {
        self.own.push(catalogs);
        self
    }

    /// The catalog: every language the registered messages speak, and the source.
    pub fn build(self) -> Catalog {
        let mut languages: HashSet<Locale> = self
            .messages
            .iter()
            .chain(&self.own)
            .flat_map(|catalogs| catalogs.languages())
            .filter_map(|tag| tag.parse().ok())
            .collect();
        languages.insert(self.source_locale.clone());
        // Framework words come after every crate's, so an app or library can word the same id its own way.
        let mut messages = self.messages;
        messages.push(&crate::m::CATALOGS);
        info!(
            source_locale = %self.source_locale,
            languages = languages.len(),
            crates = messages.len(),
            own = self.own.len(),
            "translation catalog built"
        );
        let relative_fallback_reported = languages
            .iter()
            .map(|locale| (locale.clone(), AtomicBool::new(false)))
            .collect();
        Catalog {
            inner: Arc::new(CatalogInner {
                source_locale: self.source_locale,
                messages,
                own: self.own,
                languages,
                relative_fallback_reported,
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::{TimeDelta, TimeZone, Utc};
    use chrono_tz::Europe::Amsterdam;
    use tracing_test::traced_test;

    use super::*;
    use crate::{DateStyle, RelativeUnit};

    fn locale(tag: &str) -> Locale {
        tag.parse().expect("valid locale")
    }

    /// Catalogs that speak each of `languages` and say nothing.
    macro_rules! speaking {
        ($($tag:literal),+) => {{
            static SPEAKING: Catalogs = Catalogs::new("en", 0, &[$(($tag, b"", b"")),+]);
            &SPEAKING
        }};
    }

    fn catalog(source: &str, speaking: &'static Catalogs) -> Catalog {
        Catalog::builder(locale(source))
            .with_messages(speaking)
            .build()
    }

    fn thursday() -> chrono::DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 10, 8, 12, 5, 0)
            .single()
            .expect("valid instant")
    }

    fn fallback_warnings(lines: &[&str]) -> usize {
        lines
            .iter()
            .filter(|line| line.contains("has no relative-time words"))
            .count()
    }

    #[test]
    fn dates_are_written_in_the_language_the_page_renders_in() {
        let catalog = catalog("en", speaking!("en", "nl"));
        let formatter = catalog.date_time_formatter(&locale("nl-NL"), Amsterdam);
        assert_eq!(formatter.locale(), &locale("nl-NL"));
        assert_eq!(
            formatter.date(thursday(), DateStyle::Long),
            "8 oktober 2026"
        );
    }

    #[test]
    fn a_readers_region_is_kept_on_a_page_in_its_language() {
        let catalog = catalog("en", speaking!("en", "nl"));
        let formatter = catalog.date_time_formatter(&locale("nl-BE"), Amsterdam);
        assert_eq!(formatter.date(thursday(), DateStyle::Short), "8/10/2026");
    }

    #[test]
    fn a_reader_who_names_no_region_reads_the_catalogs() {
        let catalog = catalog("en-GB", speaking!("en-GB", "nl"));
        let formatter = catalog.date_time_formatter(&locale("en"), Amsterdam);
        assert_eq!(formatter.locale(), &locale("en-GB"));
        assert_eq!(
            formatter.date(thursday(), DateStyle::Long),
            "8 October 2026"
        );
    }

    #[test]
    fn a_language_the_catalog_lacks_reads_the_source_locales_dates() {
        let catalog = catalog("en-GB", speaking!("en-GB", "nl"));
        let formatter = catalog.date_time_formatter(&locale("fr"), Amsterdam);
        assert_eq!(formatter.locale(), &locale("en-GB"));
        assert_eq!(
            formatter.date(thursday(), DateStyle::Long),
            "8 October 2026"
        );
    }

    #[traced_test]
    #[test]
    fn a_catalog_locale_icu_carries_no_words_for_writes_iso_logged_once() {
        let catalog = catalog("nl", speaking!("nl", "tlh"));
        for _ in 0..3 {
            let formatter = catalog.date_time_formatter(&locale("tlh"), Amsterdam);
            assert!(!formatter.is_localised());
            assert_eq!(formatter.locale(), &locale("tlh"));
            assert_eq!(formatter.date(thursday(), DateStyle::Long), "2026-10-08");
            assert_eq!(formatter.relative(2, RelativeUnit::Day), "P2D");
            assert_eq!(
                formatter.relative_days(thursday() + TimeDelta::days(2), thursday()),
                "2026-10-10"
            );
        }
        logs_assert(|lines| match fallback_warnings(lines) {
            1 => Ok(()),
            count => Err(format!("expected one fallback warning, saw {count}")),
        });
    }

    #[traced_test]
    #[test]
    fn a_catalog_locale_icu_carries_writes_dates_and_phrases_in_its_own_words() {
        let catalog = catalog("de", speaking!("de", "fr"));
        for (requested, full, after_tomorrow) in [
            ("de", "Donnerstag, 8. Oktober 2026", "übermorgen"),
            ("fr", "jeudi 8 octobre 2026", "après-demain"),
            ("de-AT", "Donnerstag, 8. Oktober 2026", "übermorgen"),
        ] {
            let formatter = catalog.date_time_formatter(&locale(requested), Amsterdam);
            assert!(formatter.has_relative_words());
            assert_eq!(formatter.date(thursday(), DateStyle::Full), full);
            assert_eq!(formatter.relative(2, RelativeUnit::Day), after_tomorrow);
        }
        logs_assert(|lines| match fallback_warnings(lines) {
            0 => Ok(()),
            count => Err(format!("expected no fallback warning, saw {count}")),
        });
    }

    #[test]
    fn a_stream_of_unknown_languages_adds_no_state() {
        let catalog = catalog("en", speaking!("en"));
        let before = catalog.inner.relative_fallback_reported.len();
        for tag in ["aa", "ab", "af", "ak", "am", "an", "ar", "as", "av", "ay"] {
            let formatter = catalog.date_time_formatter(&locale(tag), Amsterdam);
            assert_eq!(formatter.locale(), &locale("en"));
        }
        assert_eq!(catalog.inner.relative_fallback_reported.len(), before);
    }
}
