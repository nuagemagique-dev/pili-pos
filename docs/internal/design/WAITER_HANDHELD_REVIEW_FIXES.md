# Waiter handheld: fixes after the independent review (2026-12-24)

Two reviewers read `71b82f4..2a1eda5`. No double charge was found. This file fixes who changes what; the shared interface
in section 3 is frozen so both sides work at the same time.

## 1. Rust side

| Id | Defect | Fix |
|---|---|---|
| R1 High | A line added while a sale is being signed is marked sent and never billed: `sell_locked` reads the lines, releases the database, and `sent_entries` is `i64::MAX` | Bound `sent_entries` by the last entry id read. In the transaction that inserts the pending row, check that the order's last entry id and total are unchanged; else read again (bounded) or refuse. `store_lines` takes the signing guard. This is a shared path: a till alone must sign the same bytes as before. Own commit. |
| R2 High | A handheld session outlives the end of shift, a clock-out by a manager, a PIN change, a deactivation | End that person's handheld sessions and queued clock-ins at each of them |
| R3 High | A manual approval of an `unknown` payment shows `WaitingForSale` for ever | The client reports `FinishAtTill` when its state is `Reported(Unknown)` and the till says approved and unsold |
| R4 Med | A payment in `Ready` can be launched long after the till closed it | `payment_launch` is async; when `Ready` is older than 60 s it repeats the intent (same reference) first and launches only if the till still has it `sent` |
| R5 Med | Two original tickets for one sale | The handheld claims the original at the till before printing and releases it on failure; `do_print_missing_original` refuses with `handheld_ticket_claimed` while a claim is younger than 2 min. A claim for an original already recorded answers `already_printed` and the job is dropped |
| R6 Med | A charge reported after a manual decline is invisible at the till | Section 3: list and acknowledge. Never lost by a prune |
| R7 Med | The pairing code stays valid after the till locks | `cancel_pairing` needs no role; `access::close_session` and the idle lock void it |
| R8 Med | Five wrong guesses by anyone on the Wi-Fi void every code | Wrong secrets no longer void (128 random bits); the per-address rate limit stays |
| R9 Med | English reasons reach the screen | `payment_declined` carries no `reason` text; the raw reason goes to the log |
| R10 | `RecoveryStarted` uses no try, so a launch that always fails repeats for ever | A recovery launch reported as impossible counts as a try |

## 2. Android side

| Id | Defect | Fix |
|---|---|---|
| A1 High | No screen resolves an `unknown` handheld payment; the table stays blocked | Till page "Handhelds": list of open payments and conflicts, manager resolves with a PIN after reading the payment app's journal |
| A2 High | The till's checkout ignores approved card payments when no terminal is linked | `CheckoutViewModel` loads the order's card payments whatever the terminal setting. An empty list changes nothing |
| A3 High | `SecurityException` at launch crashes the V3H app in a loop | Catch every `RuntimeException` of the launch, answer "not opened" |
| A4 Med | Payment screens without a way out after a storage error | Show the error with "Vérifier" (recover, never charge); keep the extras in memory for the retry |
| A5 Med | A PIN lockout shows on the next person | One countdown job per person, cancelled on back and choose |
| A6 Med | CI runs no Rust test or isolation check for the branch | Rust job and wider paths in `handheld.yml` |
| A7 UX | "Estimation" shows the draft only | `table_estimate_cents` in both places |
| A8 UX | Clipped labels | No word broken without a hyphen, no label cut without an ellipsis, at V3H width with the longest real names |
| A9 | "ne parle plus avec le POS" | "ne communique plus avec le POS" |

## 3. Shared interface

`HandheldAdmin` (pos-ffi) gains, all for a manager:

```rust
pub async fn open_payments(&self) -> Result<Vec<HandheldPayment>, PosError>;
pub async fn acknowledge_conflict(&self, payment_id: i64, pin: String) -> Result<(), PosError>;
pub struct HandheldPayment { pub payment_id: i64, pub order_id: i64, pub table_label: String, pub amount_cents: i64,
    pub device_name: String, pub user_name: String, pub created_at: String, pub state: HandheldPaymentState,
    pub reference: String, pub provider_reference: Option<String> }
pub enum HandheldPaymentState { InProgress, Unknown, ApprovedUnsold, Conflict }
```

Resolving uses the existing `PosEngine.eft_resolve_by_hand`. `HandheldStatus` gains `open_payments: u32`.

`pos-handheld`: `payment_launch`, `payment_recover` stay as they are except that `payment_launch` and `print_starting` become
`async`; `TableView` gains `table_estimate_cents: i64` (sent total + draft estimate); new local code `print_already_done`;
new method `payment_not_opened(reference)` (async, returns `PaymentView`): the launch just handed out never opened. For a
charge it goes to recovery, never back to a new charge; for a recovery it counts as a try.

## Known limit

The till has its own text for `handheld_ticket_claimed` on the handheld page only. Printing the same original from another
till screen within the 2 minutes shows the generic error text: the shared texts are part of the certified build and stay
as they are.
