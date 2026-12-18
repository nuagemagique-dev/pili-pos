use serde::{Deserialize, Serialize};

use crate::types::{
    EventLabel, EventOperation, FdmWarningCode, MessageCategory, ShowPos, VatLabel,
};

// ── FDM Response Types ─────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SignResult {
    pub pos_id: String,
    pub pos_fiscal_ticket_no: i64,
    pub pos_date_time: String,
    pub terminal_id: Option<String>,
    pub device_id: String,
    pub event_operation: EventOperation,
    pub fdm_ref: FdmReference,
    /// Not checked and not printed: an absent or odd value never makes
    /// a signed answer unusable.
    #[serde(default, deserialize_with = "lenient")]
    pub fdm_sw_version: String,
    pub digital_signature: String,
    pub short_signature: Option<String>,
    pub verification_url: Option<String>,
    pub vat_calc: Option<Vec<VatCalcItem>>,
    /// Lenient, as the messages and the footer below: these parts say
    /// nothing about the signed event, and an answer the POS cannot read
    /// stays pending forever (the resend gets the same answer back).
    /// The identity, the counters and the signature stay strict.
    #[serde(default, deserialize_with = "lenient")]
    pub buffer_capacity_used: f64,
    #[serde(default, deserialize_with = "lenient")]
    pub warnings: Option<Vec<MessageItem>>,
    #[serde(default, deserialize_with = "lenient")]
    pub informations: Option<Vec<MessageItem>>,
    /// Footer lines printed at the bottom of a fiscal ticket. The
    /// FDM returns `[]` on N events and either an absent field or an
    /// empty array on others - `#[serde(default)]` accepts both shapes
    /// and yields `vec![]` when the field is missing (the v1.7 fixtures
    /// for M121 signOrder and M171 training sale omit it entirely).
    /// `null` or another shape is read as none too.
    #[serde(default, deserialize_with = "lenient")]
    pub footer: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FdmReference {
    pub fdm_id: String,
    pub fdm_date_time: String,
    pub event_label: EventLabel,
    pub event_counter: i64,
    pub total_counter: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VatCalcItem {
    pub label: VatLabel,
    pub rate: f64,
    pub taxable_amount: f64,
    pub vat_amount: f64,
    pub total_amount: f64,
    pub out_of_scope: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageItem {
    #[serde(default, deserialize_with = "lenient")]
    pub message: String,
    #[serde(default, deserialize_with = "lenient")]
    pub locations: Option<Vec<LocationItem>>,
    /// Absent or unreadable: an unknown message shown to the operator.
    #[serde(default, deserialize_with = "lenient")]
    pub extensions: ExtensionItem,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocationItem {
    pub line: i32,
    pub column: i32,
}

/// Each part is lenient: a missing or unreadable one takes its default
/// (category and code unknown, shown to the operator as optional). A
/// `showPos` outside the spec's list is read as `OPTIONAL` (shown); the
/// enum keeps its three values, which the Android FFI mirrors.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionItem {
    #[serde(default = "unknown_category", deserialize_with = "lenient_or_other")]
    pub category: MessageCategory,
    #[serde(default = "unknown_code", deserialize_with = "lenient_or_other")]
    pub code: FdmWarningCode,
    #[serde(default, deserialize_with = "lenient")]
    pub data: Option<Vec<DataItem>>,
    #[serde(default = "optional_show", deserialize_with = "lenient_or_other")]
    pub show_pos: ShowPos,
}

impl Default for ExtensionItem {
    fn default() -> Self {
        Self {
            category: unknown_category(),
            code: unknown_code(),
            data: None,
            show_pos: optional_show(),
        }
    }
}

fn unknown_category() -> MessageCategory {
    MessageCategory::Other
}

fn unknown_code() -> FdmWarningCode {
    FdmWarningCode::Unrecognized
}

fn optional_show() -> ShowPos {
    ShowPos::Optional
}

/// A value of a non-fiscal part of an FDM answer, or its default when
/// it is `null` or of another shape.
fn lenient<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// [`lenient`] for an enum whose unknown value is a variant of its own.
fn lenient_or_other<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned + LenientDefault,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_else(|_| T::lenient_default()))
}

/// What an unreadable enum value of a message becomes.
trait LenientDefault {
    fn lenient_default() -> Self;
}

impl LenientDefault for MessageCategory {
    fn lenient_default() -> Self {
        unknown_category()
    }
}

impl LenientDefault for FdmWarningCode {
    fn lenient_default() -> Self {
        unknown_code()
    }
}

impl LenientDefault for ShowPos {
    fn lenient_default() -> Self {
        optional_show()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataItem {
    pub name: String,
    pub value: String,
}

// ── FDM Status Query Response ──────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FdmStatus {
    pub device: FdmDevice,
    pub initialized: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub informations: Option<Vec<MessageItem>>,
    #[serde(default, deserialize_with = "lenient")]
    pub warnings: Option<Vec<MessageItem>>,
    /// Not lenient as a whole: an unreadable error list must not read as
    /// "no error" (each message in it is).
    pub errors: Option<Vec<MessageItem>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FdmDevice {
    pub fdm_id: String,
    #[serde(default, deserialize_with = "lenient")]
    pub fdm_sw_version: String,
    pub fdm_date_time: String,
    #[serde(default, deserialize_with = "lenient")]
    pub buffer_capacity_used: f64,
}

/// Messages-only view of a status field - the shape of the
/// per-language `messagesFR/NL/DE` aliases in the Q110 query.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FdmMessages {
    pub informations: Option<Vec<MessageItem>>,
    pub warnings: Option<Vec<MessageItem>>,
    pub errors: Option<Vec<MessageItem>>,
}

/// Q110 response: full status (EN messages) plus the same messages
/// localized to each official language via GraphQL aliases.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiLangStatus {
    #[serde(alias = "status", alias = "Status", rename = "fdmStatus")]
    pub status: FdmStatus,
    #[serde(rename = "messagesFR")]
    pub messages_fr: FdmMessages,
    #[serde(rename = "messagesNL")]
    pub messages_nl: FdmMessages,
    #[serde(rename = "messagesDE")]
    pub messages_de: FdmMessages,
}

// ── GraphQL Response Wrapper ───────────────────────────────────

#[derive(Debug, Clone, Deserialize)]
pub struct GraphQlResponse<T> {
    pub data: Option<T>,
    pub errors: Option<Vec<GraphQlError>>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GraphQlError {
    pub message: String,
    pub locations: Option<Vec<LocationItem>>,
    pub extensions: Option<serde_json::Value>,
}

impl GraphQlError {
    /// The message code (`extensions.code`), where the FDM puts it: the
    /// `message` itself is free text such as "FDM buffer is full." (POS
    /// description v2.2, error response example).
    pub fn code(&self) -> Option<&str> {
        self.extensions.as_ref()?.get("code")?.as_str()
    }
}

/// "CODE: message", so the code reaches the UI, which maps it to the
/// operator's message and to its blocking behaviour.
impl std::fmt::Display for GraphQlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.code() {
            Some(code) if !self.message.contains(code) => write!(f, "{code}: {}", self.message),
            _ => write!(f, "{}", self.message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn answer() -> serde_json::Value {
        json!({
            "posId": "CPOS0031234567",
            "posFiscalTicketNo": 1,
            "posDateTime": "2026-09-27T16:40:00.000+02:00",
            "terminalId": "POS-1",
            "deviceId": "DEV1",
            "eventOperation": "WORK_IN",
            "fdmRef": {
                "fdmId": "FDM02000425",
                "fdmDateTime": "2026-09-27T14:40:00.000Z",
                "eventLabel": "S",
                "eventCounter": 1,
                "totalCounter": 1
            },
            "fdmSwVersion": "2.2.0.5",
            "digitalSignature": "c2ln",
            "shortSignature": null,
            "verificationUrl": null,
            "vatCalc": null,
            "bufferCapacityUsed": 0.09,
            "warnings": [],
            "informations": [],
            "footer": []
        })
    }

    #[test]
    fn odd_messages_buffer_and_footer_do_not_make_the_answer_unusable() {
        let mut a = answer();
        let o = a.as_object_mut().unwrap();
        o.remove("fdmSwVersion");
        o.remove("bufferCapacityUsed");
        o.insert("footer".into(), json!(null));
        o.insert(
            "warnings".into(),
            json!([
                { "message": "no extensions" },
                { "message": "new showPos", "extensions": {
                    "category": "NEW_CATEGORY", "code": "NEW_CODE", "showPos": "ON_DEMAND" } },
                { "message": "nulls", "extensions": {
                    "category": null, "code": null, "showPos": null, "data": "x" } },
                { "extensions": { "category": "FDM", "code": "BUFFER_NEAR_FULL", "showPos": "NEVER" } }
            ]),
        );
        o.insert("informations".into(), json!("not a list"));
        let r: SignResult = serde_json::from_value(a).expect("still readable");
        assert_eq!(r.fdm_sw_version, "");
        assert!(r.buffer_capacity_used.abs() < f64::EPSILON);
        assert_eq!(r.footer, Vec::<String>::new());
        assert!(r.informations.is_none());
        let w = r.warnings.unwrap();
        assert_eq!(w.len(), 4);
        for m in &w[..3] {
            assert_eq!(m.extensions.code, FdmWarningCode::Unrecognized, "{m:?}");
            assert_eq!(m.extensions.category, MessageCategory::Other);
            assert_eq!(m.extensions.show_pos, ShowPos::Optional);
        }
        assert_eq!(w[3].extensions.code, FdmWarningCode::BufferNearFull);
        assert_eq!(w[3].extensions.show_pos, ShowPos::Never);
        assert_eq!(w[3].message, "");
    }

    #[test]
    fn the_identity_counters_and_signature_stay_strict() {
        for (field, value) in [
            ("eventOperation", json!("NEW_OPERATION")),
            ("digitalSignature", json!(null)),
            ("deviceId", json!(null)),
            ("posFiscalTicketNo", json!("one")),
        ] {
            let mut a = answer();
            a[field] = value;
            assert!(serde_json::from_value::<SignResult>(a).is_err(), "{field}");
        }
        let mut a = answer();
        a["fdmRef"]["eventCounter"] = json!(null);
        assert!(serde_json::from_value::<SignResult>(a).is_err());
    }

    #[test]
    fn an_unreadable_status_error_list_is_not_read_as_no_error() {
        let status = json!({
            "device": { "fdmId": "F", "fdmDateTime": "2026-09-27T14:40:00Z" },
            "initialized": true,
            "errors": "BUFFER_FULL"
        });
        assert!(serde_json::from_value::<FdmStatus>(status).is_err());
    }
}
