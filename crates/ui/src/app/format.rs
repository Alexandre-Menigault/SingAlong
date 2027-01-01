//! Mise en forme des textes affichés (durées, tailles, pluriels).

use singalong_core::i18n;
use singalong_core::i18n::tr;
use singalong_core::i18n::Lang;

pub(super) fn fmt_secs(total: u64) -> String {
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

pub(super) fn fmt_total(ms: u64) -> String {
    let mins = ms / 60_000;
    if mins >= 60 {
        format!("{} h {:02} min", mins / 60, mins % 60)
    } else {
        format!("{} min", mins.max(1))
    }
}

pub(super) fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", tr(if plural_form(n, i18n::lang()) { many } else { one }))
}

/// Séparateur décimal selon la langue.
pub(super) fn dec(s: String) -> String {
    if i18n::lang() == Lang::Fr {
        s.replace('.', ",")
    } else {
        s
    }
}

pub(super) fn fmt_khz(hz: u32) -> String {
    let s = format!("{:.1}", hz as f64 / 1000.0);
    format!("{} kHz", dec(s.trim_end_matches(".0").to_owned()))
}

pub(super) fn fmt_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{} {}", dec(format!("{:.1}", bytes as f64 / 1_048_576.0)), tr("MB"))
    } else {
        format!("{} {}", bytes / 1024, tr("KB"))
    }
}

/// Le pluriel s'applique dès 2 en français, et à tout sauf 1 en anglais (« 0 tracks »).
fn plural_form(n: usize, lang: Lang) -> bool {
    match lang {
        Lang::Fr => n > 1,
        Lang::En => n != 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plural_depends_on_the_language() {
        assert!(!plural_form(0, Lang::Fr) && plural_form(0, Lang::En));
        assert!(!plural_form(1, Lang::Fr) && !plural_form(1, Lang::En));
        assert!(plural_form(2, Lang::Fr) && plural_form(2, Lang::En));
    }

    #[test]
    fn durations() {
        assert_eq!(fmt_secs(5), "0:05");
        assert_eq!(fmt_secs(3_725), "1:02:05");
        assert_eq!(fmt_total(0), "1 min");
        assert_eq!(fmt_total(3_900_000), "1 h 05 min");
    }
}
