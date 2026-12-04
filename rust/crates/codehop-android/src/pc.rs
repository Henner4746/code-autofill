//! Client of the code service on the user's PC (the companion, see docs/api.md): the connection check, the long
//! poll for new codes and `used` events, SMS forwarding and used reports.

use serde_json::{Value, json};

use codehop_core::policy::classify_companion;
use codehop_core::services::Services;

use crate::book::forward_timeouts;
use crate::http::{Http, HttpError, Timeouts, enc_path};
use crate::{CODE_TTL_MS, Code, PcAddress, PcError};

/// Timeouts of the connection check and of a used report.
const SHORT: Timeouts = Timeouts::ms(8_000, 10_000);
/// The companion holds `/api/wait` for up to 45 s.
const LONG_POLL: Timeouts = Timeouts::ms(8_000, 60_000);

impl From<HttpError> for PcError {
    fn from(e: HttpError) -> Self {
        match e {
            HttpError::Status { status, body } => PcError::Http {
                status,
                error: serde_json::from_str::<Value>(&body)
                    .ok()
                    .and_then(|o| o.get("error").and_then(Value::as_str).map(str::to_string))
                    .filter(|e| !e.is_empty()),
            },
            HttpError::Io(reason) => PcError::Io { reason },
        }
    }
}

fn parse(text: &str) -> Result<Value, PcError> {
    match serde_json::from_str::<Value>(text) {
        Ok(v @ Value::Object(_)) => Ok(v),
        Ok(_) => Err(PcError::Io {
            reason: "answer is not a JSON object".into(),
        }),
        Err(e) => Err(PcError::Io {
            reason: format!("invalid JSON: {e}"),
        }),
    }
}

/// A code sent by the paired PC. Its trust follows the companion's own decision (`classify_companion`). Fails like
/// the Kotlin `Code.fromJson` did for an entry without `id` or `code`.
pub fn code_from_json(o: &Value, now: i64) -> Result<Code, PcError> {
    let str_of = |key: &str| {
        o.get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && *s != "null")
            .map(str::to_string)
    };
    let bool_of = |key: &str| o.get(key).and_then(Value::as_bool).unwrap_or(false);
    let long_of = |key: &str| o.get(key).and_then(Value::as_f64).map(|f| f as i64);
    let required = |key: &str| {
        o.get(key)
            .and_then(|v| match v {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .ok_or_else(|| PcError::Io {
                reason: format!("code without {key}"),
            })
    };
    let id = required("id")?;
    let value = required("code")?;
    let v = classify_companion(
        Services::shared(),
        bool_of("autoSubmit"),
        bool_of("spam"),
        o.get("verified").and_then(Value::as_bool),
        str_of("serviceId").as_deref(),
        bool_of("finance"),
    );
    let source = o.get("source").and_then(Value::as_str).unwrap_or("sms");
    let mut c = Code::new(
        id.clone(),
        value,
        source,
        str_of("serviceName"),
        o.get("from")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        long_of("receivedAt").unwrap_or(now),
        long_of("expiresAt").unwrap_or(now + CODE_TTL_MS),
        v.trust.into(),
        v.finance,
    );
    c.pc_id = Some(id);
    c.used = bool_of("used");
    Ok(c)
}

fn codes_of(o: &Value, now: i64) -> Result<Vec<Code>, PcError> {
    o.get("codes")
        .and_then(Value::as_array)
        .map(|list| list.iter().map(|c| code_from_json(c, now)).collect())
        .unwrap_or_else(|| Ok(Vec::new()))
}

/// One answer of the long poll: new codes, PC ids of codes marked used meanwhile, and the server's `now`.
#[derive(Clone, Debug, PartialEq)]
pub struct Wait {
    pub codes: Vec<Code>,
    pub used: Vec<String>,
    pub now: i64,
}

pub struct Pc<'a> {
    pub http: &'a Http,
    pub address: &'a PcAddress,
}

impl Pc<'_> {
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.address.url)
    }

    /// Quick connection check (`GET /api/codes`, the current codes).
    pub fn recent(&self, now: i64) -> Result<Vec<Code>, PcError> {
        let text = self
            .http
            .get(&self.url("/api/codes"), &self.address.token, &[], SHORT)?;
        codes_of(&parse(&text)?, now)
    }

    /// Long poll: waits up to 45 s for new codes (Gmail, Outlook, SMS) or `used` events. `after` is the `now` of the
    /// previous answer (server clock); `since` is the older cursor on the codes' own times, still sent for
    /// companions that do not know `after`.
    pub fn wait(&self, since: i64, after: i64, now: i64) -> Result<Wait, PcError> {
        let text = self.http.get(
            &self.url(&format!("/api/wait?since={since}&after={after}")),
            &self.address.token,
            &[],
            LONG_POLL,
        )?;
        let o = parse(&text)?;
        let codes = codes_of(&o, now)?;
        let used = o
            .get("events")
            .and_then(Value::as_array)
            .map(|events| {
                events
                    .iter()
                    .filter(|e| e.get("type").and_then(Value::as_str) == Some("used"))
                    .filter_map(|e| e.get("id").and_then(Value::as_str))
                    .filter(|id| !id.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let server_now = o
            .get("now")
            .and_then(Value::as_f64)
            .map_or(now, |f| f as i64);
        Ok(Wait {
            codes,
            used,
            now: server_now,
        })
    }

    /// Sends an SMS to the PC (`POST /api/sms`); the PC finds the code itself.
    pub fn post_sms(
        &self,
        from: &str,
        text: &str,
        received_at: i64,
        t: Timeouts,
    ) -> Result<(), PcError> {
        let body = json!({ "from": from, "text": text, "receivedStamp": received_at });
        let answer = self
            .http
            .post(&self.url("/api/sms"), &self.address.token, Some(&body), t)?;
        parse(&answer).map(|_| ())
    }

    /// Tells the PC that the code with its id `pc_id` was used here, so every other device greys it out.
    /// Idempotent on the companion. False if the PC no longer knows the code (404 `code_not_found`).
    pub fn mark_used(&self, pc_id: &str) -> Result<bool, PcError> {
        let url = self.url(&format!("/api/codes/{}/used", enc_path(pc_id)));
        match self.http.post(&url, &self.address.token, None, SHORT) {
            Ok(_) => Ok(true),
            Err(HttpError::Status { status: 404, .. }) => Ok(false),
            Err(e) => Err(e.into()),
        }
    }
}

/// Forwards an SMS whose code was found here to the paired PC, so Chrome there gets it too. A single attempt with
/// short timeouts (3 s connect, 5 s read, less when the receiver's budget runs out): the code is already on the
/// phone. `remaining_ms` is what is left of the receiver's budget.
#[uniffi::export]
pub fn pc_forward_sms(
    link: PcAddress,
    from: String,
    text: String,
    received_at: i64,
    remaining_ms: i64,
) -> Result<(), PcError> {
    let (connect, read) = forward_timeouts(remaining_ms).ok_or_else(|| PcError::Io {
        reason: "timeout".into(),
    })?;
    let t = Timeouts::ms(connect as u64, read as u64);
    Pc {
        http: &Http::new(),
        address: &link,
    }
    .post_sms(&from, &text, received_at, t)
}

/// Reports a code the user copied on the phone as used to the PC (see [`Pc::mark_used`]).
#[uniffi::export]
pub fn pc_mark_used(link: PcAddress, pc_id: String) -> Result<bool, PcError> {
    Pc {
        http: &Http::new(),
        address: &link,
    }
    .mark_used(&pc_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Caution, Trust};

    const NOW: i64 = 1_800_000_000_000;

    #[test]
    fn companion_json_to_code() {
        let o = json!({
            "id": "abc", "code": "482193", "source": "gmail", "from": "PayPal <service@paypal.de>",
            "serviceId": "paypal", "serviceName": "PayPal", "autoSubmit": false, "finance": true,
            "receivedAt": 1000, "expiresAt": 601_000
        });
        let c = code_from_json(&o, NOW).unwrap();
        assert_eq!(c.trust, Trust::Trusted);
        assert!(c.finance);
        assert!(!c.offered_directly);
        assert_eq!(c.caution, Some(Caution::Finance));
        // The companion's id is kept for POST /api/codes/:id/used and for its "used" events
        assert_eq!(c.pc_id.as_deref(), Some("abc"));
        assert_eq!(
            (c.source.as_str(), c.received_at, c.expires_at),
            ("gmail", 1000, 601_000)
        );
        assert_eq!(c.service.as_deref(), Some("PayPal"));
        assert!(!c.used && !c.test);

        let plain = code_from_json(
            &json!({"id": "x", "code": "8312", "serviceId": null, "autoSubmit": true}),
            NOW,
        )
        .unwrap();
        assert_eq!(plain.trust, Trust::Trusted);
        assert!(!plain.finance);
        assert!(plain.offered_directly);
        assert_eq!(plain.caution, None);
        assert_eq!(
            (plain.source.as_str(), plain.received_at, plain.expires_at),
            ("sms", NOW, NOW + CODE_TTL_MS)
        );
    }

    #[test]
    fn companion_finance_flag_replaces_preview() {
        // TAN wording for an otherwise ordinary service: the companion flags it, the app no longer sees the text
        let tan = json!({"id": "t", "code": "718293", "serviceId": "github", "autoSubmit": false, "finance": true});
        let c = code_from_json(&tan, NOW).unwrap();
        assert!(c.finance && !c.offered_directly);
        assert_eq!(c.caution, Some(Caution::Finance));
        // A leftover "preview" field from an old companion is ignored: no finance flag, no finance code
        let old = json!({"id": "o", "code": "482913", "serviceId": "github", "autoSubmit": true,
            "preview": "Ihre TAN für die Überweisung"});
        let c = code_from_json(&old, NOW).unwrap();
        assert!(!c.finance && c.offered_directly);
        // Missing "finance" (companion up to 1.1) counts as false
        let legacy =
            json!({"id": "l", "code": "482913", "serviceId": "github", "autoSubmit": true});
        assert!(!code_from_json(&legacy, NOW).unwrap().finance);
    }

    #[test]
    fn companion_used_flag_and_explicit_flags_are_read() {
        let o = json!({"id": "u", "code": "482913", "autoSubmit": true, "used": true});
        assert!(code_from_json(&o, NOW).unwrap().used);
        let spam = json!({"id": "s", "code": "482913", "autoSubmit": true, "serviceId": "github", "spam": true});
        assert_eq!(
            code_from_json(&spam, NOW).unwrap().caution,
            Some(Caution::Spam)
        );
        let unverified =
            json!({"id": "v", "code": "482913", "autoSubmit": true, "verified": false});
        assert_eq!(
            code_from_json(&unverified, NOW).unwrap().trust,
            Trust::Unverified
        );
        assert!(code_from_json(&json!({"code": "1"}), NOW).is_err(), "no id");
        assert!(code_from_json(&json!({"id": "1"}), NOW).is_err(), "no code");
    }

    #[test]
    fn error_answers_carry_the_companions_error_code() {
        let e: PcError = HttpError::Status {
            status: 404,
            body: r#"{"error":"code_not_found","message":"x"}"#.into(),
        }
        .into();
        assert_eq!(
            e,
            PcError::Http {
                status: 404,
                error: Some("code_not_found".into())
            }
        );
        let e: PcError = HttpError::Status {
            status: 502,
            body: "<html>".into(),
        }
        .into();
        assert_eq!(
            e,
            PcError::Http {
                status: 502,
                error: None
            }
        );
    }

    #[test]
    fn a_forward_without_budget_is_not_started() {
        let link = PcAddress {
            url: "http://127.0.0.1:9".into(),
            token: "t".repeat(16),
        };
        assert_eq!(
            pc_forward_sms(link, "x".into(), "y".into(), NOW, 999),
            Err(PcError::Io {
                reason: "timeout".into()
            })
        );
    }
}
