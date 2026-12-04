//! Codes as the extension holds them: plain JavaScript objects from the companion's WebSocket, from
//! [`codehop_core::policy::build_code`] or restored from `chrome.storage.session`. They are read leniently, with the
//! semantics the JavaScript rules had (`code.autoSubmit !== true` blocks automatic use, a missing `expiresAt` does
//! not, a missing `receivedAt` does), and turned into [`codehop_core::Code`] for the core's decisions.

use codehop_core::origin::{self, AutoSettings};
use codehop_core::{Code, Source};
use serde_json::{Map, Value, json};

/// Codes live in the extension for at most 10 minutes after they were received.
pub const CODE_MAX_AGE_MS: i64 = 10 * 60_000;

/// A code read from a JavaScript object, with the fields whose absence changes a decision kept apart.
pub struct PageCode {
    pub code: Code,
    /// `receivedAt` was a number.
    pub has_received_at: bool,
    /// `expiresAt` was a number.
    pub has_expires_at: bool,
    /// `verified` was missing or `null` (codes from the companion carry no trust flags).
    pub verified_missing: bool,
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

fn time(v: Option<&Value>) -> Option<i64> {
    v.and_then(Value::as_f64)
        .filter(|f| f.is_finite())
        .map(|f| f as i64)
}

fn text(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

impl PageCode {
    /// `None` for anything that is not an object (the JavaScript rules answered `false` for a missing code).
    pub fn from_value(v: &Value) -> Option<PageCode> {
        let o = v.as_object()?;
        let get = |k: &str| o.get(k);
        let received_at = time(get("receivedAt"));
        let expires_at = time(get("expiresAt"));
        let verified = get("verified").and_then(Value::as_bool);
        let source = match get("source").and_then(Value::as_str) {
            Some("gmail") => Source::Gmail,
            Some("outlook") => Source::Outlook,
            _ => Source::Sms,
        };
        let code = Code {
            id: text(get("id")).unwrap_or_default(),
            code: text(get("code")).unwrap_or_default(),
            source,
            from: text(get("from")).unwrap_or_default(),
            service_id: text(get("serviceId")),
            service_name: text(get("serviceName")),
            domains: get("domains")
                .and_then(Value::as_array)
                .map(|l| l.iter().filter_map(|d| text(Some(d))).collect())
                .unwrap_or_default(),
            auto_submit: get("autoSubmit") == Some(&Value::Bool(true)),
            finance: get("finance") == Some(&Value::Bool(true)),
            confidence: get("confidence").and_then(Value::as_f64).unwrap_or(0.0),
            received_at: received_at.unwrap_or(0),
            added_at: time(get("addedAt")).unwrap_or(0),
            expires_at: expires_at.unwrap_or(i64::MAX),
            used: truthy(get("used")),
            used_at: time(get("usedAt")),
            spam: Some(get("spam") == Some(&Value::Bool(true))),
            verified,
            preview: text(get("preview")),
        };
        Some(PageCode {
            code,
            has_received_at: received_at.is_some(),
            has_expires_at: expires_at.is_some(),
            verified_missing: verified.is_none(),
        })
    }

    /// May this code be filled in on this page without a click?
    pub fn auto_fill(&self, page_url: &str, s: &AutoSettings) -> bool {
        self.has_received_at && origin::should_auto_fill(&self.code, page_url, s)
    }

    /// May this code be filled in and the form submitted on its own?
    pub fn auto_submit(&self, page_url: &str, s: &AutoSettings) -> bool {
        self.has_received_at && origin::should_auto_submit(&self.code, page_url, s)
    }

    /// Still kept: not past its own deadline and received less than 10 minutes ago.
    pub fn alive(&self, now: i64) -> bool {
        self.has_expires_at
            && self.code.expires_at > now
            && !(self.has_received_at && now - self.code.received_at >= CODE_MAX_AGE_MS)
    }

    /// When the code stops being usable: its own deadline or 10 minutes after it was received, whichever comes
    /// first (the popup's countdown).
    pub fn deadline(&self) -> i64 {
        // A missing receivedAt counts as 0, as in the popup before: such a code is shown as expired
        self.code
            .expires_at
            .min(self.code.received_at.saturating_add(CODE_MAX_AGE_MS))
    }

    /// Spam or unverified codes: the OS notification shows only the first two characters. Codes from the companion
    /// carry no trust flags; there the auto-submit decision is the closest signal.
    pub fn notification_masked(&self) -> bool {
        if self.code.spam == Some(true) || self.code.verified == Some(false) {
            return true;
        }
        self.verified_missing && !self.code.auto_submit
    }

    /// What the OS notification shows of the code: "12••••" when masked, the code otherwise.
    pub fn notification_code(&self) -> String {
        if !self.notification_masked() {
            return self.code.code.clone();
        }
        let units: Vec<u16> = self.code.code.encode_utf16().collect();
        let keep = units.len().min(2);
        String::from_utf16_lossy(&units[..keep]) + &"•".repeat(units.len() - keep)
    }

    /// Everything a page (suggestion bar, popup) needs to show this code on `page_url`.
    pub fn view(&self, page_url: &str, s: &AutoSettings) -> Value {
        let c = &self.code;
        json!({
            "match": origin::matches_here(c, page_url),
            "foreign": origin::foreign_here(c, page_url),
            "display": origin::display_code(c, page_url),
            "masked": origin::mask_code(&c.code),
            "groups": origin::group_code(&c.code),
            "autoFill": self.auto_fill(page_url, s),
            "autoSubmit": self.auto_submit(page_url, s),
            "deadline": self.deadline(),
        })
    }
}

/// `{ now, autoSubmit, noAutoSubmitSites, maxAgeMs }` as the extension passes them; missing values take the
/// defaults of [`AutoSettings`].
pub fn settings(v: &Value) -> AutoSettings {
    let mut s = AutoSettings::at(time(v.get("now")).unwrap_or(0));
    if let Some(max) = time(v.get("maxAgeMs")) {
        s.max_age_ms = max;
    }
    if v.get("autoSubmit") == Some(&Value::Bool(false)) {
        s.auto_submit = false;
    }
    if let Some(sites) = v.get("noAutoSubmitSites").and_then(Value::as_array) {
        s.no_auto_submit_sites = sites.iter().filter_map(|x| text(Some(x))).collect();
    }
    s
}

/// The page view of a list of codes: `{ site, codes: [view per code, in order] }`; entries that are not objects
/// get `null`.
pub fn page_view(codes: &Value, page_url: &str, s: &AutoSettings) -> Value {
    let views: Vec<Value> = codes
        .as_array()
        .map(|list| {
            list.iter()
                .map(|c| PageCode::from_value(c).map_or(Value::Null, |p| p.view(page_url, s)))
                .collect()
        })
        .unwrap_or_default();
    let mut out = Map::new();
    out.insert("site".into(), json!(origin::site_of(page_url)));
    out.insert("codes".into(), Value::Array(views));
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;
    const MIN: i64 = 60_000;

    fn code(extra: Value) -> Value {
        let mut c = json!({
            "id": "sms:1", "code": "482913", "source": "sms", "from": "Contoso", "serviceId": "contoso",
            "serviceName": "Contoso", "domains": ["contoso.com"], "autoSubmit": true,
            "receivedAt": NOW - MIN, "expiresAt": NOW + 9 * MIN, "used": false
        });
        for (k, v) in extra.as_object().unwrap() {
            c[k] = v.clone();
        }
        c
    }

    fn page(v: Value) -> PageCode {
        PageCode::from_value(&v).unwrap()
    }

    #[test]
    fn auto_fill_needs_received_at_but_not_expires_at() {
        let s = AutoSettings::at(NOW);
        let url = "https://login.contoso.com/";
        assert!(page(code(json!({}))).auto_fill(url, &s));
        assert!(page(code(json!({ "expiresAt": null }))).auto_fill(url, &s));
        assert!(!page(code(json!({ "receivedAt": null }))).auto_fill(url, &s));
        assert!(!page(code(json!({ "autoSubmit": "yes" }))).auto_fill(url, &s));
        assert!(!page(code(json!({ "used": 1 }))).auto_fill(url, &s));
    }

    #[test]
    fn alive_and_deadline() {
        let c = page(code(json!({})));
        assert!(c.alive(NOW));
        assert!(!c.alive(NOW + 9 * MIN));
        assert_eq!(c.deadline(), NOW + 9 * MIN);
        let old = page(code(json!({ "expiresAt": NOW + 60 * MIN })));
        assert!(!old.alive(NOW + 9 * MIN));
        assert_eq!(old.deadline(), NOW + 9 * MIN);
        assert!(!page(code(json!({ "expiresAt": null }))).alive(NOW));
        assert_eq!(
            page(code(json!({ "receivedAt": null }))).deadline(),
            CODE_MAX_AGE_MS
        );
    }

    #[test]
    fn notification_mask() {
        assert_eq!(page(code(json!({}))).notification_code(), "482913");
        assert_eq!(
            page(code(json!({ "autoSubmit": false }))).notification_code(),
            "48••••"
        );
        assert_eq!(
            page(code(json!({ "verified": true, "autoSubmit": false }))).notification_code(),
            "482913"
        );
        assert_eq!(
            page(code(json!({ "verified": false }))).notification_code(),
            "48••••"
        );
        assert_eq!(
            page(code(json!({ "spam": true }))).notification_code(),
            "48••••"
        );
    }

    #[test]
    fn view_of_a_foreign_code() {
        let v = page_view(
            &json!([code(json!({})), 3]),
            "https://evil.example/",
            &AutoSettings::at(NOW),
        );
        assert_eq!(v["site"], "evil.example");
        assert_eq!(v["codes"][0]["foreign"], true);
        assert_eq!(v["codes"][0]["display"], "••••13");
        assert_eq!(v["codes"][0]["groups"], json!(["482", "913"]));
        assert_eq!(v["codes"][0]["autoFill"], false);
        assert_eq!(v["codes"][1], Value::Null);
    }

    #[test]
    fn settings_defaults() {
        let s = settings(&json!({ "now": NOW, "noAutoSubmitSites": ["contoso.com", 1] }));
        assert_eq!(s.now, NOW);
        assert!(s.auto_submit);
        assert_eq!(s.max_age_ms, origin::AUTO_MAX_AGE_MS);
        assert_eq!(s.no_auto_submit_sites, vec!["contoso.com", "1"]);
        assert!(!settings(&json!({ "autoSubmit": false })).auto_submit);
    }
}
