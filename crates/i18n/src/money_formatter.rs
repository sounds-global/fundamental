//! [`MoneyFormatter`] — an exact amount of money, written for one reader's locale.

use fixed_decimal::Decimal;
use fundamental_core::i18n::Locale;
use fundamental_core::money::Money;
use icu_decimal::DecimalFormatter;
use icu_experimental::dimension::currency::CurrencyType;
use icu_experimental::dimension::provider::currency::essentials::CurrencyEssentialsV1;
use icu_experimental::dimension::provider::currency::symbols::CurrencySymbolsV1;
use icu_experimental::provider::Baked as CurrencyData;
use icu_provider::{DataIdentifierBorrowed, DataLocale, DataPayload, DataProvider, DataRequest};
use tracing::warn;

use crate::{MoneyStyle, icu_data};

/// Writes a [`Money`] amount the way a reader in one locale expects to read it.
///
/// The symbol, where it goes and how the sign is shown come from CLDR, through ICU4X; the digits
/// are the amount's own, never rounded, so a sub-cent rate keeps every digit. A locale ICU carries
/// no currency data for writes the ISO form, `EUR 2500.00`.
pub struct MoneyFormatter {
    locale: Locale,
    written: Option<Written>,
}

/// What a locale ICU carries writes money with.
struct Written {
    data_locale: DataLocale,
    decimal: DecimalFormatter,
    essentials: DataPayload<CurrencyEssentialsV1>,
    /// The locale's minus sign, for a pattern that has no negative form of its own.
    minus: String,
}

impl MoneyFormatter {
    /// A formatter for `locale`, its region included: `en-NL` writes as a reader in the
    /// Netherlands reads English.
    ///
    /// Never fails: a locale ICU carries no currency data for renders the ISO form.
    #[must_use]
    pub fn new(locale: &Locale) -> Self {
        let carried = icu_data::icu_locale(locale).filter(|icu_locale| {
            icu_data::carries::<CurrencyEssentialsV1, _>(&CurrencyData, icu_locale, "")
        });
        let written = match carried {
            Some(icu_locale) => Written::load(&icu_locale)
                .map_err(|error| warn!(locale = %locale, %error, "no CLDR currency data for locale; rendering money in ISO form"))
                .ok(),
            None => {
                warn!(locale = %locale, "ICU carries no currency data for this locale; rendering money in ISO form");
                None
            }
        };
        Self {
            locale: locale.clone(),
            written,
        }
    }

    /// A formatter for the current translator's language, English where none is known.
    #[must_use]
    pub fn for_reader() -> Self {
        let language = fundamental_core::i18n::current()
            .and_then(|reader| reader.locale_tag().parse::<Locale>().ok())
            .unwrap_or_else(|| Locale::new("en", None::<&str>));
        Self::new(&language)
    }

    /// Writes `amount` in `style`.
    #[must_use]
    pub fn format(&self, amount: Money, style: MoneyStyle) -> String {
        let Some(written) = self.written.as_ref() else {
            return iso_form(amount, style);
        };
        written.format(amount, style).unwrap_or_else(|| {
            warn!(locale = %self.locale, denomination = amount.denomination().code(), "no CLDR currency code for denomination; rendering money in ISO form");
            iso_form(amount, style)
        })
    }
}

impl Written {
    fn load(locale: &icu_locale_core::Locale) -> Result<Self, icu_provider::DataError> {
        let data_locale = DataLocale::from(locale);
        let decimal = DecimalFormatter::try_new(locale.into(), Default::default())?;
        let essentials = DataProvider::<CurrencyEssentialsV1>::load(
            &CurrencyData,
            DataRequest {
                id: DataIdentifierBorrowed::for_locale(&data_locale),
                ..Default::default()
            },
        )?
        .payload;
        let minus = decimal
            .format_to_string(&Decimal::from(-1))
            .strip_suffix(&decimal.format_to_string(&Decimal::from(1)))
            .unwrap_or("-")
            .to_owned();
        Ok(Self {
            data_locale,
            decimal,
            essentials,
            minus,
        })
    }

    /// `amount` with the locale's symbol, placement and sign; `None` for a code CLDR cannot name.
    fn format(&self, amount: Money, style: MoneyStyle) -> Option<String> {
        let code = amount.denomination().code();
        let currency = CurrencyType::try_from_str(code).ok()?;
        let symbol = self.symbol(currency);
        let (symbol, starts_with_letter, ends_with_letter) = match symbol.as_ref() {
            Some(symbol) if !symbol.get().as_str().is_empty() => (
                symbol.get().as_str(),
                symbol.get().starts_with_letter(),
                symbol.get().ends_with_letter(),
            ),
            _ => (code, true, true),
        };
        let digits = self.decimal.format_to_string(&magnitude(amount, style));
        let essentials = self.essentials.get();
        let negative = amount.micros() < 0;
        if negative
            && let Some(pattern) = essentials.get_negative(starts_with_letter, ends_with_letter)
        {
            return Some(pattern.interpolate((digits.as_str(), symbol)).to_string());
        }
        let written = essentials
            .get_positive(starts_with_letter, ends_with_letter)
            .interpolate((digits.as_str(), symbol))
            .to_string();
        Some(if negative {
            format!("{}{written}", self.minus)
        } else {
            written
        })
    }

    /// The locale's short symbol for `currency`, `None` where CLDR has none and the code stands.
    fn symbol(&self, currency: CurrencyType) -> Option<DataPayload<CurrencySymbolsV1>> {
        let mut buffer = Default::default();
        let attributes =
            CurrencySymbolsV1::make_attributes(currency, CurrencySymbolsV1::SHORT, &mut buffer);
        DataProvider::<CurrencySymbolsV1>::load(
            &CurrencyData,
            DataRequest {
                id: DataIdentifierBorrowed::for_marker_attributes_and_locale(
                    attributes,
                    &self.data_locale,
                ),
                ..Default::default()
            },
        )
        .ok()
        .map(|response| response.payload)
    }
}

/// The absolute amount as an exact decimal, padded or trimmed for `style`.
fn magnitude(amount: Money, style: MoneyStyle) -> Decimal {
    let mut decimal = Decimal::from(amount.micros().unsigned_abs());
    decimal.multiply_pow10(-6);
    decimal.trim_end();
    // Minor digits are small per denomination; showing every micro digit is still exact.
    let minor = i16::try_from(amount.denomination().minor_digits()).unwrap_or(6);
    let whole = amount.micros() % Money::MICROS_PER_MAJOR == 0;
    if !(style == MoneyStyle::WholeWhenIntegral && whole) {
        decimal.pad_end(-minor);
    }
    decimal
}

/// `EUR 2500.00`: readable in any language.
fn iso_form(amount: Money, style: MoneyStyle) -> String {
    let sign = if amount.micros() < 0 { "-" } else { "" };
    format!(
        "{} {sign}{}",
        amount.denomination().code(),
        magnitude(amount, style)
    )
}

#[cfg(test)]
mod tests {
    use fundamental_core::money::Denomination;

    use super::*;

    fn formatter(tag: &str) -> MoneyFormatter {
        MoneyFormatter::new(&tag.parse().expect("locale"))
    }

    fn nl() -> MoneyFormatter {
        formatter("nl")
    }

    fn en() -> MoneyFormatter {
        formatter("en")
    }

    fn eur(micros: i64) -> Money {
        Money::from_micros(micros, Denomination::Eur)
    }

    #[test]
    fn nl_renders_euro_with_a_space_and_dot_grouping() {
        assert_eq!(
            nl().format(eur(2_500_000_000), MoneyStyle::WholeWhenIntegral),
            "€\u{a0}2.500"
        );
        assert_eq!(
            nl().format(eur(2_500_000_000), MoneyStyle::Exact),
            "€\u{a0}2.500,00"
        );
    }

    #[test]
    fn en_renders_euro_tight_with_comma_grouping() {
        assert_eq!(
            en().format(eur(2_500_000_000), MoneyStyle::WholeWhenIntegral),
            "€2,500"
        );
        assert_eq!(en().format(eur(99_000_000), MoneyStyle::Exact), "€99.00");
    }

    #[test]
    fn a_sub_cent_rate_keeps_every_digit() {
        assert_eq!(
            nl().format(eur(2_500), MoneyStyle::WholeWhenIntegral),
            "€\u{a0}0,0025"
        );
        assert_eq!(en().format(eur(40_000), MoneyStyle::Exact), "€0.04");
        assert_eq!(en().format(eur(37), MoneyStyle::Exact), "€0.000037");
    }

    #[test]
    fn a_negative_amount_keeps_its_sign_where_cldr_puts_it() {
        assert_eq!(en().format(eur(-1_700_000), MoneyStyle::Exact), "-€1.70");
        assert_eq!(
            nl().format(eur(-1_700_000), MoneyStyle::Exact),
            "€\u{a0}-1,70"
        );
    }

    #[test]
    fn the_dollar_is_written_as_each_locale_writes_it() {
        let usd = Money::from_micros(266_420_000, Denomination::Usd);
        assert_eq!(en().format(usd, MoneyStyle::Exact), "$266.42");
        assert_eq!(nl().format(usd, MoneyStyle::Exact), "US$\u{a0}266,42");
    }

    #[test]
    fn every_language_icu_carries_writes_its_own_placement() {
        let amount = eur(2_500_000_000);
        assert_eq!(
            formatter("de").format(amount, MoneyStyle::Exact),
            "2.500,00\u{a0}€"
        );
        assert_eq!(
            formatter("es-ES").format(amount, MoneyStyle::Exact),
            "2500,00\u{a0}€"
        );
        assert_eq!(
            formatter("fr").format(amount, MoneyStyle::Exact),
            "2\u{202f}500,00\u{a0}€"
        );
    }

    #[test]
    fn the_readers_region_is_kept() {
        assert_eq!(
            formatter("en-NL").format(eur(2_500_000_000), MoneyStyle::Exact),
            "€\u{a0}2.500,00"
        );
    }

    #[test]
    fn a_language_icu_carries_no_data_for_writes_the_iso_form() {
        for tag in ["tlh", "und"] {
            assert_eq!(
                formatter(tag).format(eur(2_500_000_000), MoneyStyle::Exact),
                "EUR 2500.00",
                "{tag}"
            );
        }
    }

    #[test]
    fn one_figure_differs_only_in_punctuation() {
        let figure = eur(123_456_789_000);
        let digits = |text: String| {
            text.chars()
                .filter(char::is_ascii_digit)
                .collect::<String>()
        };
        assert_eq!(
            digits(nl().format(figure, MoneyStyle::Exact)),
            digits(en().format(figure, MoneyStyle::Exact))
        );
    }

    #[test]
    fn a_formatter_can_be_shared_across_threads() {
        fn shareable<T: Send + Sync>() {}
        shareable::<MoneyFormatter>();
    }
}
