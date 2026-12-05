//! User-facing strings of the companion: English by default, German when the system locale is German.
//! `CODEHOP_LANG=en|de` overrides the system locale. Placeholders look like `{name}`.
//!
//! The tables are the strings of `companion/src/i18n.js`, with these differences:
//! - commands name the executable instead of npm (`codehop-companion setup outlook` for `npm run setup -- outlook`,
//!   `codehop-companion` for `npm start`, `codehop-companion autostart install` for `npm run autostart`);
//! - `setup.outlook.signIn` describes the browser sign-in (authorization code with PKCE) instead of the device code;
//! - the Node.js version check (`doctor.node.*`) is replaced by `doctor.version.ok`;
//! - `cli.usage` is new.
//!
//! Log strings never carry a full code or any message text: see [`crate::log::redact_code`].

mod tables;

use std::sync::atomic::{AtomicU8, Ordering};

/// A supported language.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    De,
}

impl Lang {
    fn table(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Lang::En => tables::EN,
            Lang::De => tables::DE,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::De => "de",
        }
    }

    fn from_base(base: &str) -> Option<Lang> {
        match base {
            "en" => Some(Lang::En),
            "de" => Some(Lang::De),
            _ => None,
        }
    }
}

pub const SUPPORTED: [Lang; 2] = [Lang::En, Lang::De];

/// 0 = not yet detected, 1 = en, 2 = de
static CURRENT: AtomicU8 = AtomicU8::new(0);

/// Unit tests that switch the language hold this lock, so they do not change it under each other.
#[cfg(test)]
pub static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn base_of(candidate: &str) -> String {
    candidate
        .trim()
        .to_lowercase()
        .split(['-', '_', '.'])
        .next()
        .unwrap_or("")
        .to_string()
}

/// Language from `env_lang` (CODEHOP_LANG), else from the system locale; anything unsupported falls back to English.
pub fn detect_lang(env_lang: Option<&str>, locale: Option<&str>) -> Lang {
    for candidate in [env_lang, locale].into_iter().flatten() {
        if let Some(l) = Lang::from_base(&base_of(candidate)) {
            return l;
        }
    }
    Lang::En
}

fn system_detect() -> Lang {
    let env = std::env::var("CODEHOP_LANG").ok();
    let locale = sys_locale::get_locale();
    detect_lang(env.as_deref(), locale.as_deref())
}

/// The current language (detected on first use).
pub fn lang() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::En,
        2 => Lang::De,
        _ => {
            let l = system_detect();
            set_lang(l);
            l
        }
    }
}

pub fn set_lang(lang: Lang) {
    CURRENT.store(
        match lang {
            Lang::En => 1,
            Lang::De => 2,
        },
        Ordering::Relaxed,
    );
}

/// Sets the language from a code ("de", "en"); unknown codes select English. Returns the language chosen.
pub fn set_lang_code(code: &str) -> Lang {
    let l = Lang::from_base(&base_of(code)).unwrap_or(Lang::En);
    set_lang(l);
    l
}

fn lookup(lang: Lang, key: &str) -> Option<&'static str> {
    lang.table()
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
}

/// The raw string of a key in a language, for tests.
pub fn raw(lang: Lang, key: &str) -> Option<&'static str> {
    lookup(lang, key)
}

/// Every key of a language, for tests.
pub fn keys(lang: Lang) -> Vec<&'static str> {
    lang.table().iter().map(|(k, _)| *k).collect()
}

/// Fills `{name}` placeholders; a placeholder without a parameter stays visible.
pub fn fill(template: &str, params: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let name_len = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(after.len());
        if name_len > 0 && after[name_len..].starts_with('}') {
            let name = &after[..name_len];
            match params.iter().find(|(k, _)| *k == name) {
                Some((_, v)) => out.push_str(v),
                None => {
                    out.push('{');
                    out.push_str(name);
                    out.push('}');
                }
            }
            rest = &after[name_len + 1..];
        } else {
            out.push('{');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// Looks up a string in the current language (English as fallback, else the key) and fills placeholders.
pub fn tr(key: &str, params: &[(&str, &str)]) -> String {
    let s = lookup(lang(), key)
        .or_else(|| lookup(Lang::En, key))
        .unwrap_or(key);
    fill(s, params)
}

/// `t!("key")` or `t!("key", name = value, ...)`; values are formatted with `Display`.
#[macro_export]
macro_rules! t {
    ($key:expr) => {
        $crate::i18n::tr($key, &[])
    };
    ($key:expr, $($name:ident = $value:expr),+ $(,)?) => {{
        let values = [$(($crate::i18n::_name(stringify!($name)), ($value).to_string())),+];
        let params: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
        $crate::i18n::tr($key, &params)
    }};
}

#[doc(hidden)]
pub fn _name(s: &'static str) -> &'static str {
    s
}

/// `HH:MM:SS` in local time: the 24-hour clock that both `en-GB` and `de-DE` print.
pub fn time_stamp() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(s: &str) -> Vec<String> {
        let mut v = Vec::new();
        let mut rest = s;
        while let Some(i) = rest.find('{') {
            let after = &rest[i + 1..];
            if let Some(j) = after.find('}') {
                v.push(after[..j].to_string());
                rest = &after[j + 1..];
            } else {
                break;
            }
        }
        v.sort();
        v
    }

    #[test]
    fn en_and_de_have_the_same_keys_and_placeholders() {
        let mut en = keys(Lang::En);
        let mut de = keys(Lang::De);
        en.sort();
        de.sort();
        assert_eq!(en, de);
        assert!(en.len() > 20);
        let mut dedup = en.clone();
        dedup.dedup();
        assert_eq!(dedup.len(), en.len(), "duplicate key");
        for k in &en {
            assert_eq!(
                placeholders(raw(Lang::De, k).unwrap()),
                placeholders(raw(Lang::En, k).unwrap()),
                "{k}"
            );
        }
    }

    #[test]
    fn no_string_is_empty_and_none_mentions_npm() {
        for l in SUPPORTED {
            for k in keys(l) {
                let s = raw(l, k).unwrap();
                assert!(!s.is_empty(), "{}:{k}", l.code());
                assert!(!s.contains("npm "), "{}:{k} still names npm", l.code());
            }
        }
    }

    #[test]
    fn language_detection() {
        assert_eq!(detect_lang(None, Some("de-DE")), Lang::De);
        assert_eq!(detect_lang(None, Some("de-AT")), Lang::De);
        assert_eq!(detect_lang(None, Some("en-US")), Lang::En);
        assert_eq!(detect_lang(None, Some("fr-FR")), Lang::En);
        assert_eq!(detect_lang(None, Some("")), Lang::En);
        assert_eq!(detect_lang(None, None), Lang::En);
        assert_eq!(detect_lang(Some("en"), Some("de-DE")), Lang::En);
        assert_eq!(detect_lang(Some("DE"), Some("en-US")), Lang::De);
        assert_eq!(detect_lang(Some("de_CH.UTF-8"), Some("en-US")), Lang::De);
        assert_eq!(detect_lang(Some("xx"), Some("de-DE")), Lang::De);
    }

    #[test]
    fn fill_placeholders() {
        assert_eq!(
            fill(
                raw(Lang::En, "server.wsConnected").unwrap(),
                &[("client", "phone")]
            ),
            "[ws] phone connected"
        );
        assert_eq!(
            fill(
                raw(Lang::De, "server.wsConnected").unwrap(),
                &[("client", "phone")]
            ),
            "[ws] phone verbunden"
        );
        assert_eq!(
            fill(raw(Lang::De, "server.wsConnected").unwrap(), &[]),
            "[ws] {client} verbunden"
        );
        assert_eq!(fill("a {b} {c d} {", &[("b", "x")]), "a x {c d} {");
    }

    /// Port of "t() fills placeholders and follows the selected language".
    #[test]
    fn t_follows_the_selected_language() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let before = lang();
        set_lang(Lang::En);
        assert_eq!(
            crate::t!("server.wsConnected", client = "phone"),
            "[ws] phone connected"
        );
        set_lang(Lang::De);
        assert_eq!(
            crate::t!("server.wsConnected", client = "phone"),
            "[ws] phone verbunden"
        );
        // A missing parameter stays visible
        assert_eq!(crate::t!("server.wsConnected"), "[ws] {client} verbunden");
        // Unknown language -> English; an unknown key is printed as it is
        assert_eq!(set_lang_code("fr"), Lang::En);
        assert_eq!(lang(), Lang::En);
        assert_eq!(set_lang_code("de_CH.UTF-8"), Lang::De);
        assert_eq!(crate::t!("no.such.key"), "no.such.key");
        set_lang(before);
    }
}
