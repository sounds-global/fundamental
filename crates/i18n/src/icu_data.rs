//! What ICU4X's compiled data carries for a locale, and the locale as ICU reads it.

use fundamental_core::i18n::Locale;
use icu_locale_core::Locale as IcuLocale;
use icu_provider::{
    DataIdentifierBorrowed, DataLocale, DataMarker, DataMarkerAttributes, DataProvider,
    DataRequest, DataRequestMetadata,
};
use tracing::warn;

/// `locale` as ICU reads it, or its language alone when ICU does not understand the whole tag.
pub(crate) fn icu_locale(locale: &Locale) -> Option<IcuLocale> {
    IcuLocale::try_from_str(&locale.to_string())
        .or_else(|error| {
            warn!(locale = %locale, %error, "locale not understood by ICU; using its language alone");
            IcuLocale::try_from_str(locale.language())
        })
        .map_err(|error| warn!(locale = %locale, %error, "language not understood by ICU"))
        .ok()
}

/// Whether `provider` answers `M` for `locale` from the language's own data, rather than from
/// the root locale it falls back to when it has none (`2026 M10 8`, `+3 d`, `¤ 2 500,00`).
pub(crate) fn carries<M, P>(provider: &P, locale: &IcuLocale, attributes: &'static str) -> bool
where
    M: DataMarker,
    P: DataProvider<M>,
{
    if locale.id.language.is_unknown() {
        return false;
    }
    let data_locale = DataLocale::from(locale);
    let request = DataRequest {
        id: DataIdentifierBorrowed::for_marker_attributes_and_locale(
            DataMarkerAttributes::from_str_or_panic(attributes),
            &data_locale,
        ),
        metadata: {
            let mut metadata = DataRequestMetadata::default();
            metadata.silent = true;
            metadata
        },
    };
    provider.load(request).is_ok_and(|response| {
        response
            .metadata
            .locale
            .is_none_or(|resolved| !resolved.language.is_unknown())
    })
}
