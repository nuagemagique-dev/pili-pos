//! Error codes of the handheld protocol.
//!
//! [`ALL`] are the codes of the server itself, [`PASSTHROUGH`] the codes of
//! `pos_engine::commands::errors` a handheld can receive unchanged. Each
//! code of both lists has a French, English and Chinese text in the
//! handheld app; any other code reaches the client as [`INTERNAL`].

/// The handheld app speaks another protocol version: update it.
pub const PROTOCOL_UNSUPPORTED: &str = "protocol_unsupported";
pub const NOT_FOUND: &str = "not_found";
pub const BAD_REQUEST: &str = "bad_request";
pub const TOO_LARGE: &str = "too_large";
/// Retry after one second.
pub const RATE_LIMITED: &str = "rate_limited";
/// Wrong, used or expired QR code (the answer never says which).
pub const PAIRING_INVALID: &str = "pairing_invalid";
pub const HARDWARE_ID_INVALID: &str = "hardware_id_invalid";
/// The hardware id of another paired device, or the till's own.
pub const HARDWARE_ID_IN_USE: &str = "hardware_id_in_use";
pub const TOO_MANY_DEVICES: &str = "too_many_devices";
/// Unknown or revoked device: wipe the token and pair again.
pub const DEVICE_UNKNOWN: &str = "device_unknown";
/// Ask for the PIN again; the drafts are kept.
pub const SESSION_EXPIRED: &str = "session_expired";
/// The till is in training mode.
pub const HANDHELD_TRAINING: &str = "handheld_training";
/// The order is on the till's screen: `table_in_use_on_till|table=N`.
pub const TABLE_IN_USE_ON_TILL: &str = "table_in_use_on_till";
/// No payment provider is set at the till.
pub const PAYMENT_DISABLED: &str = "payment_disabled";
/// The provider is not validated and the till does not accept that.
pub const SOFTPOS_UNVALIDATED: &str = "softpos_unvalidated";
/// The amount due is another one: `amount_changed|amount=CENTS`.
pub const AMOUNT_CHANGED: &str = "amount_changed";
/// This device already has a payment waiting for its result.
pub const DEVICE_PAYMENT_OPEN: &str = "device_payment_open";
/// The reference was given up before its intent arrived.
pub const PAYMENT_VOID: &str = "payment_void";
/// Approved on the handheld, declined by hand at the till: refund it.
pub const PAYMENT_CONFLICT: &str = "payment_conflict";
/// Another device prints the original of this ticket right now.
pub const HANDHELD_TICKET_CLAIMED: &str = "handheld_ticket_claimed";
/// The same `request_id` with another content.
pub const REQUEST_REUSED: &str = "request_reused";
pub const INTERNAL: &str = "internal";

/// A failure of the FDM; the parameter `detail` carries the engine's text.
pub const FDM: &str = "fdm";

/// The codes of the server itself.
pub const ALL: &[&str] = &[
    PROTOCOL_UNSUPPORTED,
    NOT_FOUND,
    BAD_REQUEST,
    TOO_LARGE,
    RATE_LIMITED,
    PAIRING_INVALID,
    HARDWARE_ID_INVALID,
    HARDWARE_ID_IN_USE,
    TOO_MANY_DEVICES,
    DEVICE_UNKNOWN,
    SESSION_EXPIRED,
    HANDHELD_TRAINING,
    TABLE_IN_USE_ON_TILL,
    PAYMENT_DISABLED,
    SOFTPOS_UNVALIDATED,
    AMOUNT_CHANGED,
    DEVICE_PAYMENT_OPEN,
    PAYMENT_VOID,
    PAYMENT_CONFLICT,
    HANDHELD_TICKET_CLAIMED,
    REQUEST_REUSED,
    INTERNAL,
];

/// The engine's codes a handheld receives unchanged.
pub const PASSTHROUGH: &[&str] = &[
    "forbidden",
    "pin_wrong",
    "pin_locked",
    "pin_required",
    "pin_setup_required",
    "user_unknown",
    "presence_only_user",
    "order_not_open",
    "order_no_lines",
    "product_unavailable",
    "product_sold_out",
    "modifier_unknown",
    "modifier_count",
    "quantity_positive",
    // `clean_note`.
    "note_too_long",
    "note_unprintable",
    // `do_create_order`.
    "dine_in_needs_table",
    "takeaway_has_no_table",
    "eft_pending",
    "eft_amount_invalid",
    "payment_incomplete",
    "previous_day_open",
    "print_original_unsupported",
    FDM,
];

/// Whether a handheld can receive `code`.
pub fn is_known(code: &str) -> bool {
    ALL.contains(&code) || PASSTHROUGH.contains(&code)
}

/// The HTTP status of a code of [`ALL`], `None` for any other code. The
/// client decides on the code, never on the status.
pub fn http_status(code: &str) -> Option<u16> {
    Some(match code {
        PAYMENT_CONFLICT => 200,
        BAD_REQUEST | HARDWARE_ID_INVALID => 400,
        DEVICE_UNKNOWN | SESSION_EXPIRED => 401,
        PAIRING_INVALID => 403,
        NOT_FOUND => 404,
        HARDWARE_ID_IN_USE
        | TOO_MANY_DEVICES
        | HANDHELD_TRAINING
        | TABLE_IN_USE_ON_TILL
        | PAYMENT_DISABLED
        | SOFTPOS_UNVALIDATED
        | AMOUNT_CHANGED
        | DEVICE_PAYMENT_OPEN
        | PAYMENT_VOID
        | HANDHELD_TICKET_CLAIMED
        | REQUEST_REUSED => 409,
        TOO_LARGE => 413,
        PROTOCOL_UNSUPPORTED => 426,
        RATE_LIMITED => 429,
        INTERNAL => 500,
        _ => return None,
    })
}
