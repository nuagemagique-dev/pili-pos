# Waiter handheld (Sunmi V3H): build plan

Status: plan, 2026-12-24, branch `claude/waiter-handheld`. Nothing here is built. Sections 2 and 6 are **frozen**: an
agent that needs a change there stops and asks the coordinator; it does not adapt its own side.

Supersedes `WAITER_HANDHELD_SYNC.md` wherever they differ (deviceId, VAT ticket on the handheld, card payment on the
handheld).

Words: **till** = the Sunmi D3 PRO running the engine. **Handheld** = the V3H (code treats V3 the same).
`E/` = `crates/pos-engine/src/`. Line numbers are those of this branch before any change.

Scope of v1: pairing by QR, PIN login, table plan, open or resume a table, products, options, kitchen note, sold-out
display, send to kitchen, pre-bill printed on the handheld, card payment of the whole table, VAT ticket printed on the
handheld. Not in v1: cash, split, tips, refunds, takeaway, X/Z, menu edit, settings, setting a product sold out,
correcting lines already sent, weighed and free-price products, gift vouchers, training mode. All of these stay on the till.

## 1. Decisions

| # | Decision | Reason |
|---|---|---|
| D1 | The handheld is a thin client. It never talks to the FDM. Till or FDM down = no sale. | Settled by the owner. |
| D2 | Four new crates in the root workspace: `pos-lan-types` (protocol, no I/O), `pos-softpos` (payment provider), `pos-lan` (till server), `pos-handheld` (client core + UniFFI). | The contract compiles alone, so packages can proceed in parallel. |
| D3 | Domain logic lives in `E/commands/handheld/`, not in the server. `pos-lan` only does TLS, auth headers, limits, routing. | Existing commands are `pub(crate)`; tests need no network. |
| D4 | HTTPS, HTTP/1.1, JSON. Server `axum` 0.8 + `axum-server` 0.7 (`tls-rustls-no-provider`) + rustls `aws_lc_rs`. | Same stack as `crates/pos-fdm-mock/Cargo.toml`, already in `Cargo.lock`. |
| D5 | Self-signed certificate made by `rcgen` 0.14 at first enable, kept in `<data_dir>/handheld/` mode 0600. The client pins SHA-256 of the certificate DER, read from the QR. | No CA, no DNS name, works with any LAN address. |
| D6 | Pairing: QR on the till screen with a single-use 16-byte secret, valid 5 min, in memory. | Physical presence at the till is the proof. |
| D7 | Two credentials: a device token (32 random bytes, SHA-256 at the till, sealed by Android Keystore on the handheld) and a user session token (memory only at the till, bound to the device). | Lost device = revoke one row; till restart = PIN again. |
| D8 | The employee's INSZ never travels. The protocol uses `staff_id`, an HMAC under a key drawn at each server start. | It is the national number. |
| D9 | The till command layer learns "who asks" from a tokio `task_local!` **Actor**, read first by `access::operator` (`E/commands/access.rs:47`). | The engine has one session and one active order. The actor reuses every role check without touching the till's session, idle lock or PIN grants. |
| D10 | The fiscal `deviceId` is replaced in **one** function, `handheld::signing_config(state)`; `posId` and `terminalId` stay the till's. | POS spec §6.3 lists handhelds as input devices; the only fiscal use is `crates/pos-fiscal/src/event.rs:74`. SPF's answer changes one function. |
| D11 | The cart is a local draft on the handheld. "Send" is one batch `{request_id, table, lines}`. | Smallest protocol; no half-built order on the till. |
| D12 | Every write has a UUID `request_id`. Its result is stored in the same transaction as the effect. | Resend is always safe. |
| D13 | **Gating is both**: cargo feature `handheld`, off by default and absent from `cert`; and a runtime switch, off by default. | The certified binary does not contain the code; a build that does still opens no port until enabled. |
| D14 | Handheld tables are **outside** the numbered migration registry, made by a separate idempotent runner in `pos-db` (feature `handheld`). Migration 110 stays free. | The registry refuses unknown versions (`crates/pos-db/src/migrate.rs:601`). With a 110, the certified build could not reopen the database. |
| D15 | Card payments reuse `eft_payments` with `terminal_kind = "handheld:<provider>"` plus a link table. | The existing rules then block the till sale and lowering edits (`EFT_PENDING`, `EFT_EDIT_PENDING`) with no new code. |
| D16 | The till checks the FDM and stores the intent **before** the card is presented; the result report signs the sale. | A charge for an unsignable sale must not start. |
| D17 | Documents are formatted by the till: `pos_print::receipt::format_receipt(&ticket, PaperWidth::Handheld)` (`crates/pos-print/src/receipt.rs:91`). The handheld receives ESC/POS bytes and calls `sendRAWData`. | The layout already exists. No fiscal layout on the handheld. |
| D18 | Changes are announced by long-poll. The server watches `PRAGMA data_version` on its own read connection. | No hook in till commands. |
| D19 | The handheld app is a separate Gradle build in `/handheld`, id `dev.nuagemagique.pilipos.waiter`, minSdk 33. | Till APK inputs, `verification-metadata.xml` and lanes stay untouched. |
| D20 | Provider choice is a till setting: `none` (default), `simulator` (only with cargo feature `handheld-simulator`), `worldline_tap` (refused unless `accept_unvalidated`). | Same rule as `CcvOpi::new` (`crates/pos-eft/src/ccv_opi.rs:277`). A simulated approval would sign a sale as paid, so shipped builds cannot contain it. |
| D21 | Training mode on the till refuses every handheld write. | Avoids a second set of rules on the handheld. |
| D22 | `UserRole::Waiter` is the "Apprenti" profile and cannot charge; "Serveur" is `UserRole::Cashier` (`docs/android/dossier/PROFILS_UTILISATEURS_FR.md:23,110`). The matrix is unchanged; login returns `can_charge`. | Changing roles would touch certified behaviour. |

Feature map (WP0 writes it, nobody else edits a manifest):

```
pos-db      handheld = []
pos-engine  handheld = ["dep:pos-lan-types", "pos-db/handheld"]
            handheld-simulator = ["handheld"]
pos-lan     depends on pos-engine { default-features = false, features = ["cert", "handheld"] }
            simulator = ["pos-engine/handheld-simulator"]
pos-softpos simulator = []
pos-handheld simulator = ["pos-softpos/simulator"]
pos-ffi     handheld = ["dep:pos-lan", "pos-engine/handheld"]
            handheld-simulator = ["handheld", "pos-lan/simulator"]
```

`cargo test --workspace` unifies features, so there the engine tests run **with** `handheld`. The existing
`-p pos-engine --no-default-features --features cert` job is the proof for "without". Both must stay green.

A handheld-enabled till is different software from the certified one. Its `posSwVersion` must be decided at release time
(open question 5); no agent changes `SW_VERSION`.

## 2. Frozen contracts

### 2.1 Transport rules

- Base `https://<ip>:<port>/v1`, default port 8743. TLS 1.3 only. Client verifies the pin **and** the handshake
  signature (a custom `ServerCertVerifier` that compares the DER hash and delegates signature checks to the provider).
- Headers: `x-pili-proto: 1` on every request (else 426 `protocol_unsupported`); `authorization: Bearer <device token>`
  on all but `/pair`; `x-pili-session: <session token>` where the table says "user".
- Body at most 64 KiB, JSON only. Requests `deny_unknown_fields`; responses ignore unknown fields. Amounts are integer
  cents. Times are RFC 3339 UTC. Tokens are base64url without padding.
- Client timeout: 5 s connect, 10 s read; 30 s for `send`, `pre-bill`, `result`; 40 s for `changes`.
- Limits: 5 paired devices, 32 connections, 20 requests/s per device. (Pair attempts: 2.9, 20.)
- Errors: HTTP status + `ErrorBody`. The client decides on `code`, never on the status.

### 2.2 Routes

| Method, path | Auth | Request → response | Engine function |
|---|---|---|---|
| POST `/pair` | QR secret | `PairRequest` → `PairReply` | `pair` |
| GET `/status` | device | → `StatusReply` | `status` |
| GET `/staff` | device | → `StaffReply` | `staff` |
| POST `/login` | device | `LoginRequest` → `LoginReply` | `login` |
| POST `/logout` | user | → `Ack` | `logout` |
| GET `/changes?tables=&menu=` | device | → `ChangesReply`, held up to 25 s | (server) |
| GET `/menu` | user | → `MenuReply` | `menu` |
| GET `/tables` | user | → `TablesReply` | `tables` |
| GET `/tables/{n}/order` | user | → `TableOrderReply` | `table_order` |
| POST `/orders/send` | user | `SendRequest` → `SendReply` | `send_order` |
| GET `/requests/{id}` | device | → `RequestStatusReply` | `request_status` |
| POST `/orders/{id}/pre-bill` | user, cashier | `PreBillRequest` → `PreBillReply` | `pre_bill` |
| POST `/payments` | user, cashier | `IntentRequest` → `IntentReply` | `payment_intent` |
| GET `/payments/{reference}` | device | → `PaymentReply` | `payment` |
| POST `/payments/{reference}/result` | **device** | `ResultRequest` → `PaymentReply` | `payment_result` |
| POST `/tickets/{event_id}/claim`, `/release` | device | see 2.9, 13 | `claim_ticket`, `release_ticket` |
| POST `/tickets/{event_id}/printed` | device | `PrintedRequest` → `Ack` | `ticket_printed` |

No other route exists; anything else is 404 `not_found`. The result route needs no user session on purpose: after a till
restart the result must still arrive. The sale is then signed for the user stored in the payment row.
A device can only read or report **its own** payments, requests and tickets (else 404).

### 2.3 Rust types: `crates/pos-lan-types/src/lib.rs`

All derive `Debug, Clone, PartialEq, Eq, Serialize, Deserialize`; enums `rename_all = "snake_case"`, except where a
`tag` is shown (internally tagged, same renaming). Token-bearing
structs get a manual `Debug` that prints `***`.

```rust
pub const PROTOCOL: u32 = 1;
pub const DEFAULT_PORT: u16 = 8743;

// ── Pairing ──
/// QR text: "PILI1:" + base64url(JSON of this).
pub struct PairingCode {
    pub v: u32,                   // PROTOCOL
    pub addresses: Vec<String>,   // "192.168.1.20", most likely first, at most 4
    pub port: u16,
    pub fingerprint: String,      // lowercase hex SHA-256 of the certificate DER
    pub secret: String,           // base64url, 16 bytes
    pub till_name: String,
}
impl PairingCode {
    pub fn encode(&self) -> String;
    pub fn decode(text: &str) -> Result<Self, PairingCodeError>;
}

pub struct PairRequest {
    pub secret: String,
    pub hardware_id: String,          // [A-Za-z0-9._:-]{4,64}; becomes the fiscal deviceId
    pub hardware_id_source: HardwareIdSource,
    pub model: String,
    pub app_version: String,
}
pub enum HardwareIdSource { Device, Typed }
pub struct PairReply { pub device_id: i64, pub device_token: String, pub device_name: String, pub till_name: String }

// ── Status, staff, login ──
pub struct StatusReply {
    pub server_time: String,
    pub till_name: String,
    pub training: bool,
    pub fdm_connected: bool,          // cached status, for display only
    pub payment: PaymentSetup,
}
pub struct PaymentSetup { pub provider: Provider, pub accept_unvalidated: bool }
pub enum Provider { None, Simulator, WorldlineTap }

pub struct StaffReply { pub staff: Vec<StaffMember> }
pub struct StaffMember { pub staff_id: String, pub name: String, pub role: StaffRole }
pub enum StaffRole { Waiter, Cashier, Admin }     // Waiter = "Apprenti"
pub struct LoginRequest { pub staff_id: String, pub pin: String }
pub struct LoginReply {
    pub session_token: String,
    pub name: String,
    pub role: StaffRole,
    pub can_charge: bool,
    pub idle_lock_seconds: u32,       // the handheld locks itself after this
}
pub struct Ack {}

// ── Changes ──
pub struct ChangesReply { pub tables_rev: String, pub menu_rev: String, pub server_time: String }

// ── Menu ──
pub struct MenuReply { pub menu_rev: String, pub categories: Vec<MenuCategory>, pub quick_notes: Vec<String> }
pub struct Names { pub name: String, pub fr: Option<String>, pub zh: Option<String> }
pub struct MenuCategory { pub id: i64, pub names: Names, pub color: Option<String>, pub products: Vec<MenuProduct> }
pub struct MenuProduct {
    pub id: i64, pub names: Names, pub code: Option<String>,
    pub price_cents: i64,             // dine-in; display only
    pub sold_out: bool,
    pub groups: Vec<OptionGroup>,
}
pub struct OptionGroup { pub id: i64, pub names: Names, pub min: i64, pub max: Option<i64>, pub options: Vec<OptionItem> }
pub struct OptionItem { pub id: i64, pub names: Names, pub price_cents: i64 }

// ── Tables and orders ──
pub struct TablesReply { pub tables_rev: String, pub zones: Vec<Zone>, pub tables: Vec<TableCard> }
pub struct Zone { pub letter: String, pub name: Option<String> }
pub struct TableCard {
    pub number: i32, pub label: String, pub zone: Option<String>,
    pub order_id: Option<i64>, pub total_cents: i64, pub line_count: i64,
    pub opened_at: Option<String>, pub opened_by_initial: Option<String>,
    pub pre_bill_printed: bool,
    pub busy: Option<TableBusy>,
}
pub enum TableBusy { OnTill, PaymentInProgress, PaymentUnknown }
pub struct TableOrderReply { pub table: TableCard, pub order: Option<OrderView> }
pub struct OrderView {
    pub order_id: i64, pub table_number: i32, pub label: String,
    pub lines: Vec<OrderLineView>,
    pub total_cents: i64,
    pub paid_cents: i64,              // approved card payments not yet in a sale
    pub due_cents: i64,               // total - paid
    pub unregistered: bool,           // lines the FDM has not signed yet
}
pub struct OrderLineView {
    pub line_id: i64, pub product_id: i64, pub name: String, pub quantity: i32,
    pub options: Vec<String>, pub note: Option<String>, pub total_cents: i64,
}

pub struct SendRequest { pub request_id: String, pub table_number: i32, pub lines: Vec<NewLine> } // lines 0..=100
pub struct NewLine { pub product_id: i64, pub quantity: i32, pub option_ids: Vec<i64>, pub note: Option<String> }
pub struct SendReply { pub order: OrderView, pub registered: Registration, pub kitchen_slip: SlipState }
/// `Pending`: the lines are on the order, the FDM has not signed them.
#[serde(tag = "state")]
pub enum Registration { Signed, Pending { code: ErrorBody } }
pub enum SlipState { Printed, NothingToPrint, NoPrinter, Failed }

pub struct RequestStatusReply { pub state: RequestState }
pub enum RequestState { Unknown, InProgress, Done }

pub struct PreBillRequest { pub request_id: String }
pub struct PreBillReply { pub document: Document, pub kitchen_slip: SlipState, pub order: OrderView }
pub struct Document { pub escpos_base64: String }

// ── Payments ──
pub struct IntentRequest { pub reference: String /* UUID v4 */, pub order_id: i64, pub expected_cents: i64 }
pub struct IntentReply { pub reference: String, pub amount_cents: i64, pub payment: PaymentSetup, pub language: String }
pub struct ResultRequest { pub result: CardResult }
#[serde(tag = "outcome")]
pub enum CardResult {
    Approved {
        amount_cents: i64, card_type: CardType, brand: Option<String>,
        provider_reference: Option<String>, authorisation_code: Option<String>,
        masked_pan: Option<String>,   // last 4 only
    },
    Declined { reason: String },
    Cancelled,
    /// The payment app was never opened. Only allowed from the `ready` state.
    NotSent { detail: String },
    Unknown { detail: String },
}
pub enum CardType { Debit, Credit, Unknown }
pub struct PaymentReply { pub reference: String, pub status: PaymentStatus, pub amount_cents: i64, pub sale: SaleState }
pub enum PaymentStatus { Sent, Approved, Declined, Cancelled, Unknown, NotSent }
#[serde(tag = "state")]
pub enum SaleState {
    NotNeeded,                                   // not approved
    Signed { event_id: i64, ticket: Document, already_printed: bool },
    Pending { code: ErrorBody },                 // retry the same call
    Remaining { due_cents: i64 },                // the till added lines meanwhile
    Blocked { code: ErrorBody },                 // finish at the till
}
pub struct PrintedRequest { pub printed_at: String }

// ── Errors ──
pub struct ErrorBody { pub code: String, pub params: BTreeMap<String, String> }
impl ErrorBody { pub fn from_engine(text: &str) -> Self; }   // "code|k=v|k=v"; "FDM..." -> code "fdm", param "detail"
```

### 2.4 Error codes

New codes, constants in `pos_lan_types::codes`, list `codes::ALL`:

| Code | HTTP | Meaning, client reaction |
|---|---|---|
| `protocol_unsupported` | 426 | update the app |
| `not_found`, `bad_request`, `too_large`, `rate_limited` | 404, 400, 413, 429 | show; retry after 1 s for 429 |
| `pairing_invalid` | 403 | wrong, used or expired QR (never says which) |
| `hardware_id_invalid`, `hardware_id_in_use` | 400, 409 | the second also covers the till's own `device_id` |
| `too_many_devices` | 409 | revoke one at the till |
| `device_unknown` | 401 | unknown or revoked: wipe the token, go to pairing; unfinished payments stay listed so the manager can compare them |
| `session_expired` | 401 | PIN again; drafts are kept |
| `handheld_training` | 409 | till is in training mode |
| `table_in_use_on_till` | 409 | the order is on the till's screen; param `table` |
| `payment_disabled`, `softpos_unvalidated` | 409 | provider `none`, or unvalidated and not accepted |
| `amount_changed` | 409 | param `amount`: reload the order, ask again |
| `device_payment_open` | 409 | this device already has a payment in `sent` |
| `payment_void` | 409 | this reference was given up before the intent arrived |
| `payment_conflict` | 200, in `Blocked` | approved here, declined by a manager at the till: refund on the payment app |
| `request_reused` | 409 | same `request_id`, other content (a bug) |
| `internal` | 500 | generic text + raw detail in the log only |

Engine codes passed through unchanged, `codes::PASSTHROUGH`: `forbidden`, `pin_wrong`, `pin_locked`, `pin_required`,
`pin_setup_required`, `user_unknown`, `presence_only_user`, `order_not_open`, `order_no_lines`, `product_unavailable`,
`product_sold_out` (use the constant `sold_out::refuse_if_sold_out` returns), `modifier_unknown`, `modifier_count`,
`quantity_positive`, note and table codes returned by `clean_note` and `do_create_order`, `eft_pending`,
`eft_amount_invalid`, `payment_incomplete`, `previous_day_open`, `print_original_unsupported`, `fdm`. A code outside both
lists reaches the client as `internal`. New engine-side codes stay out of `errors::ALL`, because
`crates/pos-engine/tests/error_codes.rs` demands Vue texts and a `pos-ffi` test counts them.

### 2.5 Payment crate: `crates/pos-softpos`

No Android code and no network. It builds an "app launch" and reads what comes back.

```rust
pub struct ChargeRequest { pub reference: String, pub amount_cents: i64, pub language: String } // always EUR
pub struct AppLaunch { pub action: String, pub package: Option<String>, pub extras: BTreeMap<String, String> }
/// `extras` of the returned intent; `None` when the app returned nothing.
pub struct AppResponse { pub extras: Option<BTreeMap<String, String>> }

pub enum Outcome {
    Approved(Approval), Declined { reason: String }, Cancelled, Unknown { detail: String },
}
pub struct Approval {
    pub amount_cents: i64, pub card_type: CardType, pub brand: Option<String>,
    pub provider_reference: Option<String>, pub authorisation_code: Option<String>, pub masked_pan: Option<String>,
}
pub enum CardType { Debit, Credit, Unknown }

pub trait SoftPosProvider: Debug + Send + Sync {
    fn kind(&self) -> ProviderKind;
    fn charge(&self, request: &ChargeRequest, session: &str) -> Result<AppLaunch, SoftPosError>;
    /// Ask what became of `session`. Never starts a new charge.
    fn recover(&self, session: &str) -> Result<AppLaunch, SoftPosError>;
    fn read_charge(&self, request: &ChargeRequest, response: &AppResponse) -> Outcome;
    fn read_recovery(&self, request: &ChargeRequest, response: &AppResponse) -> Outcome;
}
pub enum ProviderKind { Simulator, WorldlineTap }
pub fn provider(kind: ProviderKind, accept_unvalidated: bool) -> Result<Box<dyn SoftPosProvider>, SoftPosError>;
pub enum SoftPosError { Unvalidated, NotInThisBuild, InvalidRequest(String) }

/// Pure state machine; `pos-handheld` persists every returned state before acting on it.
pub enum ChargeState {
    Requested,                    // reference drawn, intent not confirmed by the till
    Ready,                        // till accepted, app not opened
    Launched,                     // written BEFORE startActivity
    Recovering { tries: u32 },    // written before the recovery launch
    Resolved(Final),              // outcome known or given up as unknown; not acknowledged by the till
    Reported(Final),              // till acknowledged
    Signed,                       // sale signed; ticket held
}
pub enum Final { Approved(Approval), Declined { reason: String }, Cancelled, NotSent { detail: String }, Unknown { detail: String } }
pub enum Event {
    IntentAccepted, IntentRefused { code: String }, GaveUp, Launching, Answer(Outcome), NoAnswer,
    RecoveryStarted, RecoveryAnswer(Outcome), Acknowledged, SaleSigned, Restarted,
}
pub fn next(state: &ChargeState, event: Event) -> Result<ChargeState, InvalidTransition>;
```

Transition rules (tests enumerate every pair):

- `Requested`/`Ready` + `GaveUp`, `IntentRefused` or `Restarted` → `Resolved(NotSent)`. These are the only ways to `NotSent`.
- `Ready` + `Launching` → `Launched`. No state after `Launched` can ever launch a charge again.
- `Launched` + `Answer(Approved|Declined|Cancelled)` → `Resolved`. `Launched` + `Answer(Unknown)`, `NoAnswer` or
  `Restarted` → `Recovering { tries: 0 }`.
- `Recovering` + final answer → `Resolved`; + `Unknown` → next try; after 3 tries → `Resolved(Unknown)`.
- `Resolved`/`Reported(Unknown)` + `RecoveryAnswer(final)` → `Resolved(final)` (a later manual recovery).
- A provider reply counts as approved only if the amount **and** the reference match the request. Missing reference,
  other amount, "no such transaction", malformed JSON → `Unknown`, never `Declined`.

**Simulator** (feature `simulator`): action `dev.nuagemagique.pilipos.waiter.SIMULATE_PAYMENT`, own package, extras
`SIM_SESSION`, `SIM_KIND` (`charge|recover`), `SIM_REFERENCE`, `SIM_AMOUNT`; reply `SIM_RESULT` (`approved|declined|
cancelled|unknown`), `SIM_REFERENCE`, `SIM_AMOUNT`, `SIM_BRAND`. The activity offers: approve, decline, cancel, lose the
answer after approving, lose it after declining, kill the process.

**Worldline Tap on Mobile, unvalidated.** Source: `docs/internal/research/research_worldline.md:1145-1235`. The live
documentation host is refused by this environment's proxy, so the mapping was **not** re-read against it.
Action `com.worldline.payment.action.PROCESS_TRANSACTION`, package `eu.softpos.softposwrapper.wl`, string extras
`WPI_SERVICE_TYPE` (`WPI_SVC_PAYMENT` / `WPI_SVC_LAST_TRANSACTION`), `WPI_VERSION` `"2.1"`, `WPI_SESSION_ID`,
`WPI_REQUEST` `{"currency":"EUR","requestedAmount":1022,"reference":"…"}`; reply `WPI_RESPONSE`. Recovery reuses the
original session id. `authorizedAmount` may be a number or a string. Brand through `pos_eft::brand::normalize`. An
`errorCondition` maps to `Declined` or `Cancelled` only when the research text says that no money moved; all others are
`Unknown`. `WPI_RESULT_SUCCESS` with `WPI_ACTION_CODE_ASK_SIGNATURE` is still `Approved`: the money moved. The module header repeats: not validated by Worldline, never run on a device.

### 2.6 UniFFI interface seen by Kotlin: `crates/pos-handheld`

`uniffi =0.32.2`, library name `pos_handheld`, Kotlin package `dev.nuagemagique.pilipos.waiter.core`. Async methods run on
the object's own tokio runtime. The records below mirror 2.3 (`uniffi::Record`), without tokens.

```rust
#[uniffi::export(with_foreign)]
pub trait SecretStore: Send + Sync {                 // Android Keystore AES-GCM
    fn seal(&self, plain: Vec<u8>) -> Result<Vec<u8>, SecretError>;
    fn open(&self, sealed: Vec<u8>) -> Result<Vec<u8>, SecretError>;
}
#[derive(uniffi::Record)] pub struct DeviceInfo {
    pub hardware_id: Option<String>, pub model: String, pub app_version: String,
}

#[derive(uniffi::Object)] pub struct HandheldClient { .. }
#[uniffi::export] impl HandheldClient {
    #[uniffi::constructor] pub fn open(data_dir: String, secrets: Arc<dyn SecretStore>, info: DeviceInfo) -> Result<Arc<Self>, HandheldError>;
    pub fn phase(&self) -> Phase;                    // Unpaired | LoggedOut{till_name} | LoggedIn{user}
    /// Waits for the next event. One consumer.
    pub async fn next_event(&self) -> ClientEvent;
    pub async fn pair(&self, qr_text: String, typed_hardware_id: Option<String>) -> Result<(), HandheldError>;
    pub async fn forget_till(&self) -> Result<(), HandheldError>;   // refused while a payment is not Reported or Signed
    pub async fn staff(&self) -> Result<Vec<StaffMember>, HandheldError>;
    pub async fn login(&self, staff_id: String, pin: String) -> Result<UserView, HandheldError>;
    pub async fn logout(&self) -> Result<(), HandheldError>;
    pub async fn menu(&self) -> Result<MenuView, HandheldError>;    // cached in SQLite, refreshed by menu_rev
    pub async fn tables(&self) -> Result<TablesView, HandheldError>;
    pub async fn table(&self, number: i32) -> Result<TableView, HandheldError>;  // order + draft + payment

    // Draft: local, survives restart, one per table.
    pub fn draft(&self, table: i32) -> Result<DraftView, HandheldError>;
    pub fn draft_add(&self, table: i32, line: NewLine) -> Result<DraftView, HandheldError>;   // checks min/max of options
    pub fn draft_set_quantity(&self, table: i32, line_key: String, quantity: i32) -> Result<DraftView, HandheldError>; // 0 removes
    pub fn draft_set_note(&self, table: i32, line_key: String, note: Option<String>) -> Result<DraftView, HandheldError>;
    pub fn draft_clear(&self, table: i32) -> Result<(), HandheldError>;
    /// Send, or resend the same request if the last answer was lost.
    pub async fn draft_send(&self, table: i32) -> Result<SendView, HandheldError>;

    pub async fn pre_bill(&self, order_id: i64) -> Result<PrintJob, HandheldError>;

    // Payment. Kotlin only launches what it is given and returns the extras.
    pub async fn payment_start(&self, order_id: i64, expected_cents: i64) -> Result<PaymentView, HandheldError>; // -> Ready
    /// Persists `Launched`, then returns the launch. Fails if already launched.
    pub fn payment_launch(&self, reference: String) -> Result<AppLaunch, HandheldError>;
    pub async fn payment_answer(&self, reference: String, extras: Option<HashMap<String, String>>) -> Result<PaymentView, HandheldError>;
    pub fn payment_recover(&self, reference: String) -> Result<AppLaunch, HandheldError>;
    pub async fn payment_give_up(&self, reference: String) -> Result<PaymentView, HandheldError>; // before launch only
    pub fn open_payments(&self) -> Result<Vec<PaymentView>, HandheldError>;

    // Printing.
    pub fn print_jobs(&self) -> Result<Vec<PrintJob>, HandheldError>;
    pub fn print_starting(&self, job_id: String) -> Result<(), HandheldError>;   // persisted before sendRAWData
    pub fn print_done(&self, job_id: String) -> Result<(), HandheldError>;       // then acknowledged to the till
    pub fn print_failed(&self, job_id: String, code: String) -> Result<(), HandheldError>; // nothing came out
}

pub enum ClientEvent { TablesChanged, MenuChanged, Link { online: bool, fdm_connected: bool, training: bool },
    PaymentChanged { reference: String }, SessionExpired, Unpaired, Closed }
pub struct DraftView { pub table: i32, pub lines: Vec<DraftLine>, pub estimate_cents: i64, pub state: DraftState }
pub enum DraftState { Editing, Sending, Unconfirmed }          // the last two lock the draft
pub struct SendView { pub order: OrderView, pub registered: bool, pub pending: Option<ErrorView>, pub kitchen_slip: SlipState }
pub struct PaymentView { pub reference: String, pub table: i32, pub order_id: i64, pub amount_cents: i64,
    pub step: PaymentStep, pub message: Option<ErrorView>, pub ticket_job: Option<String> }
pub enum PaymentStep { ReadyToLaunch, InPaymentApp, NeedsRecovery, Reporting, WaitingForSale, Signed,
    Remaining { due_cents: i64 }, Declined, Cancelled, Unknown, NotCharged, FinishAtTill }
pub struct PrintJob { pub id: String, pub kind: PrintKind, pub escpos: Vec<u8>, pub state: PrintState }
pub enum PrintKind { PreBill, VatTicket }
pub enum PrintState { Waiting, Unsure }                        // Unsure: restarted while printing
pub enum HandheldError { Offline, Server { error: ErrorView }, Local { code: String }, Closed }
pub struct ErrorView { pub code: String, pub params: HashMap<String, String> }
```

Behaviour the client core guarantees, so Kotlin holds no rule:

- Background loops: `changes` long-poll; report every `Resolved` payment at once, then every 2, 4, 8 … 30 s until
  `NotNeeded`, `Signed`, `Remaining` or `Blocked`.
- An `Unconfirmed` draft is resent automatically with the same `request_id` for 5 min. After that the waiter taps
  "resend". Dropping it is allowed only when `GET /requests/{id}` answers `unknown`.
- No new charge while another payment of this device is in `Launched` or `Recovering`: the provider only remembers the last one.
- `Unsure` asks the waiter "Did the ticket come out?": yes → `print_done`; no → print again.
- A `VatTicket` job with `already_printed` is never created.

Local SQLite (`<data_dir>/handheld.db`, WAL, `synchronous=FULL`):

```sql
CREATE TABLE till (id INTEGER PRIMARY KEY CHECK(id = 1), name TEXT NOT NULL, addresses TEXT NOT NULL,
  port INTEGER NOT NULL, fingerprint TEXT NOT NULL, device_id INTEGER NOT NULL, sealed_token BLOB NOT NULL);
CREATE TABLE cache (key TEXT PRIMARY KEY, rev TEXT NOT NULL, json TEXT NOT NULL);
CREATE TABLE drafts (table_number INTEGER PRIMARY KEY, lines_json TEXT NOT NULL,
  state TEXT NOT NULL DEFAULT 'editing' CHECK(state IN ('editing','sending','unconfirmed')),
  request_id TEXT, first_sent_at TEXT);
CREATE TABLE payments (reference TEXT PRIMARY KEY, session_id TEXT NOT NULL UNIQUE, provider TEXT NOT NULL,
  order_id INTEGER NOT NULL, table_number INTEGER NOT NULL, amount_cents INTEGER NOT NULL CHECK(amount_cents > 0),
  language TEXT NOT NULL, state TEXT NOT NULL, state_json TEXT NOT NULL, sale_json TEXT,
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
CREATE TABLE print_jobs (id TEXT PRIMARY KEY, kind TEXT NOT NULL, event_id INTEGER, escpos BLOB NOT NULL,
  state TEXT NOT NULL CHECK(state IN ('waiting','printing','printed','acked')), created_at TEXT NOT NULL);
```

Finished rows older than 30 days are pruned at start; anything unfinished never is.

### 2.7 Till FFI: `android/rust/pos-ffi/src/handheld.rs` (`#[cfg(feature = "handheld")]`)

A separate object, because `scripts/android/check_command_parity.py` demands a certified command behind every
`impl PosEngine` export.

```rust
#[derive(uniffi::Object)] pub struct HandheldAdmin { .. }
#[uniffi::export(async_runtime = "tokio")] impl HandheldAdmin {
    #[uniffi::constructor] pub fn new(engine: Arc<PosEngine>) -> Arc<Self>;
    pub async fn start_if_enabled(&self) -> Result<HandheldStatus, PosError>;   // called after engine open; no role
    pub async fn status(&self) -> Result<HandheldStatus, PosError>;             // Admin, like all below
    pub async fn set_enabled(&self, enabled: bool) -> Result<HandheldStatus, PosError>;
    pub async fn set_provider(&self, provider: String, accept_unvalidated: bool) -> Result<HandheldStatus, PosError>;
    pub async fn begin_pairing(&self, device_name: String) -> Result<PairingView, PosError>;   // QR text + expiry
    pub async fn cancel_pairing(&self) -> Result<(), PosError>;
    pub async fn revoke(&self, device_id: i64) -> Result<HandheldStatus, PosError>;
}
pub struct HandheldStatus { pub enabled: bool, pub listening: Option<String>, pub provider: String,
    pub accept_unvalidated: bool, pub simulator_build: bool, pub devices: Vec<PairedDevice> }
pub struct PairedDevice { pub id: i64, pub name: String, pub hardware_id: String, pub typed: bool,
    pub paired_at: String, pub last_seen_at: Option<String>, pub revoked: bool }
```

### 2.8 Till database: `crates/pos-db/src/handheld.rs` (feature `handheld`)

`pub fn ensure_schema(conn: &Connection) -> Result<(), DbError>` runs in one transaction when the engine opens, only in
handheld builds. Purely additive: no `ALTER`, no trigger or index on existing tables, no row in the migration registry.
Highest migration in use is 109; 110 is free and stays free.

```sql
CREATE TABLE IF NOT EXISTS handheld_schema (version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL DEFAULT (datetime('now')));

CREATE TABLE IF NOT EXISTS handheld_settings (
  id INTEGER PRIMARY KEY CHECK(id = 1),
  enabled INTEGER NOT NULL DEFAULT 0 CHECK(enabled IN (0,1)),
  port INTEGER NOT NULL DEFAULT 8743 CHECK(port BETWEEN 1024 AND 65535),
  provider TEXT NOT NULL DEFAULT 'none' CHECK(provider IN ('none','simulator','worldline_tap')),
  accept_unvalidated INTEGER NOT NULL DEFAULT 0 CHECK(accept_unvalidated IN (0,1)));
INSERT OR IGNORE INTO handheld_settings (id) VALUES (1);

CREATE TABLE IF NOT EXISTS handheld_devices (
  id INTEGER PRIMARY KEY, name TEXT NOT NULL, hardware_id TEXT NOT NULL,
  hardware_id_source TEXT NOT NULL CHECK(hardware_id_source IN ('device','typed')),
  model TEXT NOT NULL, token_hash TEXT NOT NULL UNIQUE,
  paired_by_insz TEXT NOT NULL, paired_at TEXT NOT NULL DEFAULT (datetime('now')),
  last_seen_at TEXT, revoked_at TEXT, revoked_by_insz TEXT);
CREATE UNIQUE INDEX IF NOT EXISTS idx_handheld_devices_live
  ON handheld_devices(hardware_id) WHERE revoked_at IS NULL;
CREATE TRIGGER IF NOT EXISTS handheld_devices_no_delete BEFORE DELETE ON handheld_devices
BEGIN SELECT RAISE(ABORT, 'handheld_devices rows are never deleted'); END;

CREATE TABLE IF NOT EXISTS handheld_requests (
  request_id TEXT PRIMARY KEY, device_id INTEGER NOT NULL REFERENCES handheld_devices(id),
  kind TEXT NOT NULL CHECK(kind IN ('send','pre_bill','payment_void')),
  body_hash TEXT NOT NULL, order_id INTEGER, reply_json TEXT,
  created_at TEXT NOT NULL DEFAULT (datetime('now')));

CREATE TABLE IF NOT EXISTS handheld_payments (
  payment_id INTEGER PRIMARY KEY REFERENCES eft_payments(id),
  device_id INTEGER NOT NULL REFERENCES handheld_devices(id),
  conflict_json TEXT);
INSERT OR IGNORE INTO handheld_schema (version) VALUES (1);
```

The device table is the audit of pairing and revocation. `handheld_requests` rows are pruned after 7 days.

**Rollback to the certified build:** allowed when no request is pending at the FDM and no `handheld:%` payment is `sent`
or `unknown`. `HandheldAdmin.set_enabled(false)` refuses while either is true and says which. The certified build then
ignores the extra tables. WP3 proves this with a test that opens such a database without the feature.

### 2.9 Amendments (coordinator, after WP0 and WP1; they win over the text above)

1. `ChangesReply` gains `fdm_connected: bool` and `training: bool`: `Link` needs no `/status` poll.
2. `MenuReply.quick_notes` is `Vec<Names>`: `name` is what is sent, `zh` is display only (the nine default notes have a
   Chinese text in `slip_chinese.rs`).
3. `PaymentStep` gains `Requested` (intent not confirmed by the till). `payment_start` returns a `PaymentView` with that
   step when the till's answer is lost, and called again for an order with a `Requested` payment it retries the same
   reference. `payment_give_up` works from `Requested` and `ReadyToLaunch`.
4. `PaymentStep::Reporting` becomes `Reporting { approved: bool }`.
5. `PrintJob` gains `table_label: String` and `amount_cents: i64`.
6. `TableView` carries `card`, `order`, `draft`, `payment`; `TablesView` cards carry `draft_count: u32`.
7. `draft_send` on an empty draft is allowed when the order has `unregistered` lines: it sends `lines: []`.
8. Local codes (`HandheldError::Local`, constants in `pos-handheld`): `offline`, `qr_invalid`, `qr_version`, `draft_locked`,
   `draft_empty`, `payment_open`, `payment_state`, `payment_app_missing`, `print_no_paper`, `print_cover_open`,
   `print_overheated`, `print_unavailable`, `storage`, `not_paired`, `login_required`.
9. `HandheldAdmin` does **not** use `async_runtime = "tokio"`: it follows `pos-ffi`'s own rule (join handle on the engine's
   runtime, `core.rs`). `uniffi/tokio` is removed from the feature.
10. `PairingView { qr_text: String, expires_at: String, device_name: String }`. The screen polls `status()` every 2 s while
    the QR is shown.
11. `set_enabled(false)` refuses with `handheld_payment_open` or `handheld_sign_pending`.
12. A session id for the provider is drawn once per payment and never reused for another one.

After the review (`WAITER_HANDHELD_REVIEW_FIXES.md`, R1 to R10):

13. `POST /tickets/{event_id}/claim` (device, no body read, → `TicketClaimReply { already_printed: bool }`) and
    `POST /tickets/{event_id}/release` (device → `Ack`). The handheld claims the original of a sale before it prints it and
    releases it when nothing came out. For 2 minutes `do_print_missing_original` answers `handheld_ticket_claimed`; the
    claim gets the same code while the till prints. Table `handheld_ticket_claims`.
14. `payment_launch` and `print_starting` are async. A `Ready` older than 60 s repeats its intent first: `payment_void` or
    `request_reused` ends the payment as not charged, any other failure leaves it ready and nothing is launched.
    `print_starting` of a VAT ticket fails with `offline` when the till cannot be asked (the job waits) and with the local
    code `print_already_done` when the till printed it (the job is gone).
15. The till answers `payment_void` to a repeated intent of a payment that is `unknown` (it restarted, 10 minutes went by).
    `payment_start` then closes that reference and starts a new one with the same tap.
16. `payment_not_opened(reference)`: the launch never opened. A charge goes to the recovery, a recovery uses up a try; after
    three the payment is `Unknown`.
17. `payment_declined` has no `reason`: the payment app's own text goes to the log.
18. A payment a manager approves by hand after it was unknown is `FinishAtTill`, not `WaitingForSale`, until it is sold.
19. `HandheldAdmin::open_payments()`, `acknowledge_conflict(payment_id, pin)` and `HandheldStatus.open_payments`. Who took
    note of a conflict, and when, stays in the append-only table `handheld_conflict_acks`.
20. Wrong pairing secrets do not void the code (128 random bits; the limit per address stays). It ends after 5 minutes, at
    any login, lock or logout at the till, and by `cancel_pairing`, which needs no role.
21. End of shift (also when the FDM does not sign it), a signed clock-out, a new PIN and a closed account end the person's
    handheld sessions and the clock-ins they queued.
22. `TableView.table_estimate_cents`: what is on the table with the draft added.

## 3. Payment sequence and crash table

```
 1 HH    draw reference + session id, persist Requested
 2 HH→T  POST /payments {reference, order_id, expected_cents}
 3 T     cashier? provider on? not training? table not on the till's screen? check_request (order open, no split draft,
         nothing open on it)? amount = total - approved-unused > 0 and == expected?
 4 T     FDM operational now? no sign request awaiting an answer? booking day not overdue?
 5 T     one transaction: device has no 'sent' payment; eft_payments row 'sent'; handheld_payments row
 6 T→HH  IntentReply;  HH persists Ready
 7 HH    persist Launched, THEN start the payment app
 8 HH    app answers; persist Resolved BEFORE anything else
 9 HH→T  POST /payments/{ref}/result, repeated until acknowledged
10 T     resolve the row. Not approved → done, table free
11 T     approved → do_checkout_split with one terminal part per approved unused payment of the order, as the row's user
12 T→HH  Signed + ticket bytes;  HH persists the print job
13 HH    persist printing, print, persist printed, POST /tickets/{id}/printed
```

Step 5 runs under `signing::acquire`, so `booking()` (`E/commands/mod.rs:119`) can be checked and no sale or Z slips in.

Rules at step 10-11, `payment_result` in order:
1. The row already has `used_event_id` → `Signed` (rebuilt by `copy::printable_original`, `E/commands/copy.rs:324`).
2. Unknown reference and `NotSent` → store a `payment_void` tombstone, reply `NotSent/NotNeeded`. A late intent with that
   reference is then refused. Unknown reference with any other result → 404 and an error log.
3. `Approved` with another amount → stored as `Unknown`.
4. Row `sent`/`unknown` → `eft::resolve`. A stored final answer wins; if it is `declined` by hand and the handheld says
   approved → `conflict_json` + `payment_conflict`.
5. Approved → sale. `payment_incomplete` → `Remaining`. An FDM error or awaited answer → `Pending`. Any other refusal → `Blocked`.

| Dies when | Left at the till | Left on the handheld | Card | Recovery |
|---|---|---|---|---|
| HH before 2 | nothing | Requested | no | restart → NotSent → reported → tombstone |
| Wi-Fi during 2-6 (request lost) | nothing | Requested | no | retry same reference, or give up → tombstone |
| Wi-Fi during 2-6 (reply lost) | `sent` | Requested | no | retry returns the same intent; give up → `not_sent`, table free |
| HH in Ready | `sent` | Ready | no | restart → NotSent |
| HH between "persist Launched" and the app opening | `sent` | Launched | no | restart → recovery; provider has nothing → Unknown → manager |
| HH or payment app during the tap | `sent` | Launched | maybe | restart → recovery with the original session id |
| HH after the answer, before persisting | `sent` | Launched | maybe | same |
| HH in Resolved | `sent` | Resolved | known | restart → report again |
| HH lost, broken or wiped | `sent`, after 10 min `unknown` | gone | maybe | manager reads the provider's journal, `do_eft_resolve_by_hand` (`E/commands/eft.rs:596`), then cashes the order at the till |
| Wi-Fi at 9 | `sent` | Resolved | known | repeat until acknowledged |
| Reply lost at 12 | sale signed | Resolved | charged | repeat → rule 1 → same ticket |
| Till before 5 commits | nothing | Requested | no | retry |
| Till during the tap | `sent` → `unknown` at restart (`recover_after_crash`, `eft.rs:99`) | Launched | maybe | result from `unknown` is accepted |
| Till between 10 and 11 | `approved`, unused | Resolved | charged | repeat → rule 5 signs. The till can also cash it: the payment shows as unsettled |
| Till while signing | `approved`, sign request pending | Resolved | charged | existing recovery resends the stored bytes; repeat → rule 1 |
| FDM before 4 | nothing | Requested | no | refused, no charge |
| FDM between 4 and 11 | `approved`, unused | Resolved | charged | `Pending`; repeat until the FDM is back. No VAT ticket before that |
| Till adds lines during the tap | `approved`, total higher | Resolved | charged | `Remaining{due}` → second intent; both payments settle one sale |
| Paper out or HH dies at 13 | sale signed, no print recorded | printing | charged | `Unsure` question, or `do_print_missing_original` at the till (`E/commands/delivery.rs:665`) |
| Device revoked during a payment | row set to `unknown` | token dead | maybe | manager resolves by hand |

No double charge: a reference launches once; the till refuses a second intent on an order with an open payment
(`check_request`, `eft.rs:207`), and after `Unknown` nothing but recovery or a manager frees the table.

Sends (kitchen) and pre-bills:

| Dies when | State | Recovery |
|---|---|---|
| Before the lines commit | nothing at the till | resend inserts |
| After commit, before signing | lines on the order, unsigned; request stored | resend with the same id signs only |
| Signed, reply lost | done | resend returns the current order |
| FDM down | lines on the order, `Pending` | resend later; the till shows them as unsent and can send them |
| Pre-bill reply lost | stored reply returned. Till crash between signing and storing: a second pre-bill is signed | acceptable: a pre-bill may be issued again |

## 4. Engine changes

All code below is under `#[cfg(feature = "handheld")]` unless marked **refactor** (pure extraction, no change of behaviour).

New files:

| File | Content |
|---|---|
| `crates/pos-db/src/handheld.rs` | 2.8 schema and queries |
| `E/commands/handheld/mod.rs` | `HandheldState` (settings cache, pairing slot, sessions, staff key, in-progress requests), exports |
| `E/commands/handheld/actor.rs` | `task_local! ACTOR`, `Actor { user, device_id, hardware_id, pre_bill: Mutex<Option<FiscalTicket>> }`, `current()`, `signing_config(state)` |
| `E/commands/handheld/admin.rs` | enable, provider, pairing, revoke; each starts with `access::operator(state, Access::Admin)` |
| `E/commands/handheld/{login,views,orders,payments,tickets}.rs` | the functions named in 2.2, `pub async fn f(state: &AppState, caller: &Caller, request) -> Result<Reply, ErrorBody>` |

`Caller { device: DeviceRow, session: Option<SessionRow> }` is built by `handheld::authenticate(state, device_token, session_token)`.
User sessions end after 15 min without a user request (long-poll and result reports do not count).

Edits to existing files:

| File, place | Change |
|---|---|
| `E/commands/access.rs:47` `operator` | first statement: if an actor is set, check `access.allows(actor.user.role)` and return that user |
| `E/commands/tables.rs:251, 391`; `checkout.rs:180`; `social.rs:165` | `let config = signing_config(state)?`; without the feature the helper is the same lock-and-clone as today (**refactor**) |
| `E/commands/signing.rs:214` `PendingContext::Sale`, `PreBill` | field `#[cfg(feature = "handheld")] #[serde(default, skip_serializing_if = "Option::is_none")] handheld: Option<i64>`. Without the feature the stored JSON is unchanged. The match arms need `..` |
| `signing.rs:923` `follow_up` | origin set → `deliver` gets a config copy with `printer_address = None` (outcome `NoPrinter`, nothing recorded). Pre-bill: not printed at the till; stored in the actor when the actor is that device. Drawer never opens. Bar and kitchen slips keep the real config, since they fall back to `printer_address` (`bar_slip.rs:46`) |
| `E/commands/order.rs:82`, `modifiers.rs:170` | **refactor**: extract `add_line_locked(&Connection, …)` and `add_with_modifiers_locked(&Connection, …)`; the commands call them |
| `E/commands/eft.rs:118, 173, 207, 398, 416` | visibility `pub(crate)`; **refactor**: `check_request` takes the "terminal free?" check as a separate function |
| `crates/pos-db/src/queries/eft.rs:281` `in_flight` | `AND terminal_kind NOT LIKE 'handheld:%'`. No such row exists without handhelds, so the result is the same. Needed so that the till's terminal, abort and staff switch ignore a tap elsewhere |
| `E/commands/eft.rs:517` `do_eft_check` | a `handheld:%` row is returned as stored; the till's terminal is not asked |
| `E/state.rs`, `E/engine.rs`, `E/background.rs` | cfg-gated field `handheld: HandheldState`; `ensure_schema` at open; a 60 s sweep (`sent` for more than 10 min → `unknown`; prune) |
| `E/commands/mod.rs`, `crates/pos-db/src/lib.rs` | `#[cfg(feature = "handheld")] pub mod handheld;` |

Function notes:

- **login**: `auth::authenticate` (`auth.rs:49`), which carries the PIN throttle shared with the till. A user without a PIN
  is refused (`pin_required`). It does not call `open_login_session`. Clock-in: if `open_shifts` lacks the user, run
  `social::clock_in_if_off_shift` in the actor scope after replying; a failure is retried at the next send.
- **send_order**: refuse if training or `session_rules.active_order()` is this table's order → `do_create_order` → one
  transaction: lines, notes (`clean_note`), request row → `do_sign_table_order`. If the till voided the empty order in
  between, the transaction fails as a whole; retry once.
- Synchronous commands (rusqlite, bcrypt) run in `spawn_blocking` with `ACTOR.sync_scope`; a task-local does not follow
  `tokio::spawn`. Spawned tasks today (`bar_slip.rs`, `slip_printers.rs`, `social.rs`, `hubrise.rs`) must not call
  `access::operator`; a test asserts that they run with no actor.
- **menu**: `do_get_menu`-equivalent queries, minus `sold_by_weight`, `open_price` and gift vouchers.
- The server stops on `state.shutdown_token` and drops its `Arc<Engine>`; otherwise `PosEngine::shutdown` waits for its bound.

Why the till is unaffected: without the feature nothing new is compiled but four extractions and one `NOT LIKE`. With the
feature and the switch off no port opens and no actor is ever set. WP3 proves it: record the signed request JSON of a
P, pre-bill, sale and WorkIn before the change and compare byte for byte after it, in both builds (fixed clock and ids, or
those fields normalised).

### Deviations (WP3)

How to call the engine: module doc of `E/commands/handheld/mod.rs`.

- `HandheldState` is in `SessionRules`, not `AppState`: the testkit builds `AppState` field by field without the feature.
- `ensure_schema` returns `rusqlite::Result` (`pos-db` has no `DbError`).
- The functions that only use the database or check a PIN are plain `fn` on `&AppState`: the server wraps them in
  `spawn_blocking`. It runs each async write in a task of its own, so a lost connection never drops one half-way.
- Clock-in after a login: the server calls `sign_clock_ins` after it replied. The next send tries again, once its lines
  are stored and before its P.
- Settings are read from the database at each request, without a cache. Switched off, `authenticate` says `not_found`.
- Admin functions return the engine's error text. New codes, whose UI texts WP6b writes: `handheld_payment_open`,
  `handheld_sign_pending`, `handheld_disabled`, `handheld_name_invalid`, `handheld_provider_invalid`.
- A repeated intent checks the FDM again; for a payment already closed it gets `payment_void`; with another device, order
  or amount, `request_reused`.
- After an approval, the sale answers `pending` (not `blocked`) for training, an overdue day, `eft_pending` and an
  internal error: the money is taken and the sweep signs later. `GET /payments` then says `pending` with `fdm`, no detail.
- An approval reported for a payment with any other final status is a conflict, not only for one declined by hand.
- The sweep checks the FDM itself when a handheld is logged in and the till is not: the monitor does not poll then.
- `not_sent` is accepted from `sent` and from `unknown`. Of the masked PAN only the last four digits are kept.
- Two edits of the till are in every build, not one: `eft::in_flight` leaves out `handheld:%`, and `do_eft_check` returns
  such a payment as stored. Without the second, a till back on a build without the feature would ask its own terminal
  about a card it never saw. A build without the feature makes no such row.

### Deviations (review fixes, shared with the till)

Three edits are in every build. None changes the bytes of a till alone (`handheld_till_bytes.rs`, both builds).

- **A sale** (`checkout.rs`, `signing.rs`): it read the order, then stored the request, then marked every entry of the order as
  sent. A line added between the first two steps was never billed. `OrderBasis` (last entry id, total, still open) is now checked
  in the transaction that stores the request; when it moved the sale reads again, 5 times at most, then `signing_busy`. Only
  the entries that were read are marked.
- **The provisional bill** (`tables.rs`) could show such a line without its order event. Same check, and the line is
  registered first.
- **The table order** was bounded by its last entry already, and **the split bill** checks the table again when it writes
  the draft: tested, no change. `store_lines` of a handheld waits for the signing lock, so its lines never land in between.
- Hooks under the feature only: `access.rs` (pairing code), `auth.rs`, `social.rs`, `signing.rs` (sessions), `delivery.rs`
  (claimed original).

### Deviations (WP4 to WP6a, paper)

- `pos-lan`: a connection may be idle 30 s, not 10: the client keeps its connections for 20 s. At most 12 of the 32
  connections and 60 requests per second come from one address, besides the 20 per second per device. HTTP/1.1 only.
- `/changes` without revisions is answered at once. With them, the server remembers per device which FDM and training
  flags it told last. The client leaves the revisions out after a failed poll, so a till that is back is seen at once.
- A server that cannot listen (port taken) is no error: `listening` is `None`, and `status` tries again.
- 2.7: `handheld_admin(engine)` is an async exported function, not a constructor of `HandheldAdmin`: hygiene rule H1
  allows no constructor but `PosEngine::open`.
- A request belongs to the hardware id, not to the pairing: a handheld paired again can confirm or take back an old draft.
  Its old payments stay for the manager (`FinishAtTill`).
- A reply of `/pair` that is lost: the device is paired at the till and unknown to the handheld. The manager removes it,
  then a new code works (`hardware_id_in_use` before that; a refused code is not used up).
- A payment a manager approves by hand is cashed at the till; the handheld shows `FinishAtTill` until then (2.9, 18).
- Paper: `PaperWidth::Handheld`, 384 dots and 32 columns, which `pos.json` cannot name. The 58 mm of the Epson is 35
  columns. The bytes start with `ESC @`, `FS .`, `ESC t 19`: Sunmi printers start in double-byte GB18030, and `FS .` then
  `ESC t n` is the order of Sunmi's documentation (19 is CP858). No cut. Not verified on a device: the `€` of CP858, font B
  (`ESC M 1`), double height (`GS !`), the QR code by `GS ( k`, and whether 4 lines of feed reach the tear bar.

## 5. Threat model

Attacker: a guest on the same Wi-Fi, a lost handheld, a dishonest waiter.

| Threat | Answer |
|---|---|
| Unpaired client | Every route but `/pair` needs a device token. `/pair` needs a live QR with a secret of 128 random bits, valid 5 minutes and only during the manager's session. The port is closed unless enabled. |
| Open Wi-Fi: listening, false till | TLS 1.3 with a pinned certificate; no fallback, no "accept anyway". The false till cannot sign the handshake. |
| Replay | Inside TLS not possible; from the client, `request_id` and `reference` make a repeat harmless. |
| Lost or revoked device | Revocation is checked on every request and ends its sessions and long-poll. The token is sealed by Keystore. A PIN is still needed to order. No INSZ or PIN is stored on the device. |
| PIN guessing | Engine throttle, shared with the till, plus the device rate limit. Note: a paired device can lock a colleague out for up to 15 min. |
| Waiter calling manager commands | Whitelisted routes only; roles checked by the engine command itself; admin functions are not reachable from the server. |
| Forged approval | The till cannot verify a SoftPOS answer. A person who extracts the token and logs in as a cashier can report a false approval. Limits: intent first, exact amount, own device, one use, Keystore, user recorded. Detection: daily comparison with the provider's statement, `terminal_kind` tells handheld payments apart. **Accepted residual risk.** |
| Simulator in production | Not compiled in; the till also refuses `simulator`. A simulator build shows a permanent banner on both devices. |
| Denial of service | Connection, body and rate limits, 10 s header timeout. The signing lock is taken only by authenticated writes. Flooding the Wi-Fi itself is out of scope: the till keeps working. |
| Secrets in logs | Tokens, PIN, QR secret and card receipt never logged; `Debug` redacts them; a test greps the captured log. |

Recommendation for the site: a staff-only Wi-Fi network, and a fixed DHCP lease for the till.

## 6. Work packages

Order: **WP0 → (WP1, WP2, WP3 in parallel) → (WP4, WP5 in parallel) → (WP6, WP7 in parallel) → WP8**. WP1 and WP2 also need
nothing but WP0. No file appears in two packages. If a needed file is not listed as yours, ask the coordinator.

| WP | Agent | Owns (exclusive) | Needs |
|---|---|---|---|
| 0 Scaffold | Rust | root `Cargo.toml`, `Cargo.lock`; `Cargo.toml` of the 4 new crates, `pos-db`, `pos-engine`; `android/rust/pos-ffi/Cargo.toml`, `android/rust/Cargo.lock`; all of `crates/pos-lan-types/`; stub `lib.rs` of the 3 other crates (handed over after WP0); `scripts/handheld/check_isolation.sh` | - |
| 1 UI/UX | Designer | `docs/internal/design/WAITER_HANDHELD_UX.md`, `docs/internal/design/waiter-handheld/` | plan |
| 2 Payment | Payment | `crates/pos-softpos/src/`, `crates/pos-softpos/tests/` | WP0 |
| 3 Engine | Rust | files of section 4; `crates/pos-engine/tests/handheld_*.rs` | WP0 |
| 4 Server | Rust | `crates/pos-lan/src/`, `crates/pos-lan/tests/` | WP3 |
| 5 Client core | Rust (second agent if possible) | `crates/pos-handheld/src/`, `crates/pos-handheld/tests/`, `crates/pos-handheld/uniffi.toml` | WP2; end-to-end tests WP4 |
| 6a Till FFI | Rust | `android/rust/pos-ffi/src/handheld.rs`, its `mod` line in `lib.rs`, `android/rust/pos-ffi/tests/handheld.rs` | WP4 |
| 6b Till screen | Android | `android/app/src/handheld/**` (Kotlin, strings fr/en/zh), `android/app/src/handheldOff/**`, `android/app/build.gradle.kts`, `android/pos-core/build.gradle.kts` | 6a, WP1 |
| 7 V3H app | Android | `/handheld/**`, `.github/workflows/handheld.yml`, `scripts/handheld/build_apk.sh` | WP5, WP1 |
| 8 Review | Reviewer | nothing; reports findings to the owner of the file | all |

**WP0.** `pos-lan-types` complete with 2.3 and 2.4. Dependencies all added now, versions already in the lock stay the same
(`git diff Cargo.lock` shows only additions). `check_isolation.sh`: `cargo tree` of `pos-engine --no-default-features
--features cert` and of `pos-ffi` (default) contain none of `pos-lan`, `pos-lan-types`, `pos-softpos`, `rcgen`.
Accept: golden JSON test per type; QR round trip, wrong prefix, version and length refused; `ErrorBody::from_engine` on
plain, coded and FDM texts; both existing workspaces still build with `--locked`.

**WP1.** Portrait 6.7", one hand, dark theme, tokens of `docs/BRAND.md` and `docs/UX-DESIGN-GUIDE.md` (one Volt button per
screen, JetBrains Mono for figures, touch targets of at least 48 dp). Screens: pairing (scan, typed serial, refused), staff
and PIN, tables, order (products, options, note, draft), sending states, pre-bill, payment (each `PaymentStep`), ticket
printing (`Unsure`), offline and FDM-down banners, simulator banner; and the till's settings page (switch, provider, QR
with countdown, devices, revoke). Every code of 2.4 gets a fr/en/zh text. Text for an unknown payment says plainly: do not
charge again.
Accept: one mock-up and one state list per screen; a string table with keys, no key missing in a language.

**WP2.** 2.5 complete. Accept: exhaustive state × event test; a property test that no path contains two `Launching`; no path
from `Launched` to `NotSent`; Worldline golden requests and replies from the research file, incl. string amounts, missing or
other reference, other amount, unknown `errorCondition`, invalid JSON; `Unvalidated` without acceptance; `NotInThisBuild`
without the feature; no PAN beyond 4 digits in any output.

**WP3.** Section 4. Tests use `pos-engine-testkit` and the FDM mock. Accept, at least:
1. Signed bytes unchanged for till operations (see section 4), feature on and off.
2. Handheld P, pre-bill, sale and WorkIn carry the handheld's `deviceId` and the till's `posId`, `terminalId`; a resend after
   a lost FDM answer still does.
3. The till's logged-in user, active order, idle timer and PIN grants are untouched by handheld traffic.
4. Same `request_id` twice, also concurrently and after a restart → lines once; other body → `request_reused`.
5. Every till row of the crash table, with a crash injected at each commit.
6. Till terminal payment and handheld payment on two tables at the same time; `do_eft_abort` does not touch the latter.
7. Role matrix per function; Apprenti gets `forbidden` on pre-bill and payment; training refused; revoked device refused.
8. A database with handheld tables and data opens in a build without the feature.
9. The till opens the table during a tap: it can add lines, cannot pay or lower the total, and gets a clean
   `order_not_open` once the handheld's sale is signed.
10. `table_in_use_on_till`, `amount_changed`, `Remaining`, `payment_conflict`, tombstone.

**WP4.** Accept: real TLS over loopback; wrong pin, missing token, revoked token, wrong proto version, large body, unknown
field, unknown route; a table-driven test that lists all routes and their required auth; long-poll wakes on a till write
within 1 s and ends on shutdown; enable and disable free the port; log capture holds no secret; certificate file mode 0600.

**WP5.** Starts on 2.3 and WP2; its end-to-end tests are written last, once WP4 is merged. Accept: end to end against the real `pos-lan` + engine + FDM mock, with a proxy in the test that drops the request
or the reply at each step; kill and reopen the client in every `ChargeState`; after each scenario: at most one launch, one
sale, one ticket. Draft survives restart; `Unconfirmed` cannot be edited; `forget_till` refused with an open payment.
Bindings generate with `android/rust/uniffi-bindgen`.

**WP6.** 6a: every admin function refuses a non-manager. If `check_command_parity.py --hygiene` objects to the new file,
stop and report; do not loosen the script. 6b: with `-PpiliHandheld=true` the build passes `--features handheld` to cargo
and adds the `handheld` source set, which contributes a `FeatureEntry` and a `SettingsEntry` by Hilt `@IntoSet`, as
`nightly/NightlyModule.kt` does. Without the property: same cargo arguments and source sets as today. Accept: unit tests of
the view model; a CI build with and without the property; without it `NavRegistry` holds no handheld route.

**WP7.** Thin Compose app: Hilt, same versions through the catalog `../android/gradle/libs.versions.toml` (read only), theme
copied from `android/app/.../ui/theme`. Modules `:core` (cargo-ndk + bindgen, copied from `android/pos-core`) and `:app`.
Printer: `com.sunmi:printerlibrary`, `sendRAWData`, status check before each job. Payment: `registerForActivityResult`;
exact `<queries>` for the provider package; no overlay windows. QR: CameraX + ZXing core. Simulator activity in `debug` only.
Hardware id: `Build.getSerial()`; if refused, the manager types the serial printed on the device label. `FLAG_SECURE` on the
PIN screen, no backup, no cleartext traffic, no kiosk mode.
`scripts/handheld/check_strings.py` (also owned by WP7): every code of `codes::ALL` and `PASSTHROUGH` has a text in 3 languages.
Accept: CI green (`assembleDebug`, `lint ktlintCheck detekt test`), view-model tests with a fake client for each
`PaymentStep`, process death during the payment app covered by a Robolectric test. **No device test is possible now; the
report must say so.**

**WP8.** Reads the diff against this plan, runs every gate, then tries to break: double charge, double sale, lost approval,
waiter reaching manager functions, change of till bytes, secret in log. Reports severity, file:line, failing scenario.

Gates (all from the repo root; nothing is "done" before they pass, or the report says which did not run and why):

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings          # here: add --exclude pili-pos if webkit2gtk is missing
cargo test --workspace --no-fail-fast                          # same
cargo clippy -p pos-engine --all-targets --no-default-features --features cert -- -D warnings
cargo test   -p pos-engine --no-default-features --features cert
bash scripts/handheld/check_isolation.sh
(cd android/rust && cargo fmt --all --check \
  && cargo clippy --workspace --all-targets --locked -- -D warnings \
  && cargo test --workspace --locked \
  && cargo clippy -p pos-ffi --all-targets --locked --features handheld -- -D warnings \
  && cargo test -p pos-ffi --locked --features handheld)
python3 scripts/android/check_command_parity.py --strict
python3 scripts/android/check_command_parity.py --hygiene
bash scripts/android/check_lock_parity.sh                      # needs `cargo fetch` in both workspaces first
python3 scripts/handheld/check_strings.py                      # from WP7 on
```

Gradle runs in GitHub Actions only: Google Maven and the Android SDK are refused here. `handheld.yml` triggers on
`workflow_dispatch` and on pushes to `claude/waiter-handheld` that touch `handheld/**`, `crates/pos-handheld/**`,
`crates/pos-softpos/**` or `crates/pos-lan-types/**`.

## 7. Contradictions, risks, questions

What the repo contradicts:

1. `docs/android/DECISIONS.md:350` promises "No listening port". True for the certified build, false for a handheld build.
   The dossier of that build must say so.
2. `docs/android/LANES.md` calls `crates/`, `android/rust` and the root `Cargo.toml` frozen; `docs/android/ANDROID_FREEZE.md`
   says nothing is frozen yet. This plan follows the latter; the coordinator should confirm.
3. `UserRole::Waiter` is the Apprenti and cannot charge (D22). Restaurants must give waiters the "Serveur" profile.
4. `Build.getSerial()` works only for a device owner with `READ_PHONE_STATE`
   (`android/app/.../provisioning/DeviceIdReader.kt`). This app is not device owner, so the typed serial is likely the
   normal case. The certified app allows no such fallback; the SPF must accept it.
5. The other app, `pili-handheld`, is device owner with a kiosk lock. On the same V3H it would block both this app and the
   payment app.
6. `android.yml` runs by hand or on tags, and `test.yml`/`android-rust.yml` skip `claude/*` branches: start them by hand.
7. `scripts/android/lane_paths.py --check` already fails on this branch (11 problems, none from this work).
   `check_lock_parity.sh` fails here until the crates are fetched.

Risks: Tap on Mobile has no abort service; Bancontact on it is unconfirmed; the package must be whitelisted by Worldline;
the raw ESC/POS code page (CP858) and QR on Sunmi's `sendRAWData` are untested; Android's Wi-Fi sleep may slow the long-poll.

Questions, simple:

1. **SPF**: does each handheld need its own `deviceId` under the till's `posId` and `terminalId`? (assumed yes)
2. **SPF**: may the `deviceId` be the serial printed on the device, typed at pairing?
3. **Worldline**: is the V3H accepted, does it take Bancontact, and will they whitelist our app?
4. **Owner**: is this V3H only for this app, or shared with `pili-handheld`?
5. **SPF/owner**: does the handheld version need its own certification file and `posSwVersion`? (assumed yes, after the main one)
