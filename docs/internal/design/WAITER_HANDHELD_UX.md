# Waiter handheld: screens and behaviour (WP1)

Builds on `WAITER_HANDHELD_PLAN.md`. Texts: `waiter-handheld/strings.csv`. Pictures: `waiter-handheld/mockups/index.html`
(frame ids such as `M1` below), main path in `mockups/overview.png`. Section 10 lists what the frozen contracts lack.

## 1. Rules for every screen

**Frame.** 360×800 dp, portrait only. Do **not** copy `PiliDensity` (it maps to 1920): provide
`Density(widthPx / 360f, fontScale = 1f)`. At 6.7", 48 dp is about 9 mm and 56 dp about 11 mm.

**Theme.** `PiliColors`, `PiliTypography`, `PiliButton`, `tapScale` copied unchanged. In `PiliDimens` only `headerHeight` = 56
and no `cartWidth`. Dark only; violet `PiliColors.Training` when the till is in training mode.

| Item | Value |
|---|---|
| Main button (Volt, `Primary`) | 64 dp high, 19 sp bold, always at the bottom. At most one in the top layer; tables, staff, PIN, "printed" and `Unsure` have none |
| Other buttons | 56 dp, 17 sp; line actions, header icons and chips 48 dp; gap at least 8 dp |
| Text | body 16 to 18 sp, captions 14 sp, nothing smaller in the app |
| Figures | JetBrains Mono; amount to charge 44 sp; total 26 sp; `41,30 €` with a no-break space |
| Product | name first (UI language), then `code · category`. The category is left out when the name starts with it (`lineCategory`). Same names occur in several categories, so the line is needed |
| Margins | 16 dp sides (screen edges are unreliable); 8 dp in the product grid |

**Thumb.** Everything on the main path is in the lower half: send, pay, zones, last-added strip, draft lines (bottom-aligned).
The header holds only back, search, status and account.

**Contrast** (computed): Brume on Encre 17.6, on Ardoise 14.3; secondary on Encre 7.6, on Ardoise 6.2; ink on Volt 16.9, on amber
10.7, on red 5.9; red on Ardoise 4.8; Brume on violet 4.2, so the training banner is 18 sp bold (large text). Colour never stands alone: every
state has a word. Category stripes are decoration.

**Header** (`AppHeader`, reduced, 56 dp): back or logo · title and subtitle · search (menu only) · status light · initial of the user (48 dp).
The light shows the worst state: red `POS` when offline, else `FDM` green or red. A tap on light or initial opens the account sheet (S1).

**Banners** under the header, 48 dp, one at a time, first match wins: offline (red) → training (violet) → FDM down (red) →
table state (amber) → `hh_pay_open_banner` / `hh_ticket_waiting_banner` (amber, button `hh_pay_view` / `hh_ticket_print`) → idle warning (amber, last 30 s).
The simulator strip (cyan, 32 dp) is separate, always visible, above any banner.

**Toasts** (`ToastOverlay`): under the header, success 3 s, error until tapped. A result that needs an action is never a toast.

**Feedback.** Press scale 0.95 / 100 ms, `AddBeep` and a short vibration on add, 200 ms green flash on the changed line. Payment result: long vibration.

### Double tap and accidental payment

1. **Input guard**: after any screen or sheet change, main buttons ignore touches for 600 ms. Volt buttons of successive screens share a
   place; this stops a double tap from passing through.
2. **Single shot**: an accepted tap on send, bill, charge, check, print or resend disables the button until the call has ended. The view model
   holds the flag, not the composable.
3. **Payment needs three separate taps**: table, Payer, Encaisser with the amount in its label. No long press or swipe pays.
4. From Encaisser to the result, back (button and gesture) does nothing. Before it, back cancels freely.
5. Product tiles are the exception: each tap adds one.
6. After a payment left the app, no screen offers a new charge unless the step is `Declined`, `Cancelled`, `NotCharged` or `Remaining`.

### Tap counts (ceilings; adding one is a defect)

| Path | Taps |
|---|---|
| Log in | 1 + 4 digits |
| Free table, 3 products of the open category, send | 6: table, 3 products, Vérifier, Envoyer. +1 per category change |
| Occupied table, 3 products, send | 7: Ajouter is the extra one |
| Bill | 2: table, Addition |
| Pay | 3: table, Payer, Encaisser; then the card |
| After an approved payment | 0: prints and returns to the tables |

Vérifier costs one tap on purpose: the till shows the cart at all times, the phone cannot, and a sent line can only be corrected at the till.

## 2. Flow

```
Pairing P1 → P2 → Staff L1 → PIN L2 → Tables T1
T1 ─ free table ──────→ Menu M1 ─ Vérifier → Order O1 ─ Envoyer → T1 + toast E2
T1 ─ table with order → Order O2 ─ Ajouter → M1
                               ├─ Addition → A1 → T1 + toast
                               └─ Payer → C1 ─ Encaisser → C2 → payment app → K1 → T1
```
A table with a draft opens on the order (O1). Back: M1 → O1 if there is a draft or an order, else T1; O1/O2 → T1. The draft always stays.

**At start**, before login, in this order: update needed (`protocol_unsupported`: `hh_update_*`, no button) → `print_jobs()` with `Unsure` (K3) →
`open_payments()` not finished (payment screen of its step) → login or pairing. These screens show only table and amount.

## 3. Pairing and login

**P1 Serial number.** Only when `DeviceInfo.hardware_id` is null. Asked before the scan, so typing does not use up the code's 5 minutes.
Field 56 dp, system keyboard, upper case; Continuer enabled when `[A-Za-z0-9._:-]{4,64}`.
**P2 Scan.** Camera, 260 dp frame, instruction. A Pili code is taken at once → `pair()`. Another QR: toast `hh_err_qr_invalid`, keeps scanning.
Camera refused: `hh_pair_camera_denied` + `hh_pair_camera_allow`. While pairing: spinner `hh_pair_working`.
**P3 Refused.** Text of the code. Scanner à nouveau → P2; Corriger le numéro de série → P1 (only if typed). Offline: `hh_err_offline`, same buttons.
Success: L1 with toast `hh_pair_done`. Revoked: P1/P2 with `hh_unpaired_notice`; unfinished payments stay reachable.

**L1 Staff.** Tiles in 2 columns, 156×88, initial, name, role. Bottom: language (`SegmentedControl`), kept on the device. After a lock: reason and
tables with a kept draft. Loading: 6 grey tiles. Empty: `hh_login_empty`. Offline: banner, tiles from memory disabled, retry every 5 s.
**L2 PIN.** `PinPad` unchanged (keys 96×72, gap 12), bottom-aligned, `FLAG_SECURE`. The 4th digit sends; pad disabled meanwhile (`hh_pin_checking`).
Wrong: dots cleared, 300 ms shake, red text. Locked (L3): pad at 40 %, countdown in seconds. Other codes: red text, back to L1.

**Lock.** After `idle_lock_seconds`, warning 30 s before. Drafts kept, opens on L1; the same person returns to their table. The timer stands still from
Encaisser until the ticket is done. `session_expired` behaves like a lock.

## 4. Tables (T1 to T4)

Grid of 3 columns, tile 104×96 (`TableCard`): label 22 sp, initial 24 dp, amount 16 sp, last line. Free: outline only, grey. Occupied: Ardoise fill. Last line, first match:
`PaymentUnknown` red → `PaymentInProgress` grey → own draft amber → `OnTill` grey → pre-bill amber → minutes. Zone headers;
zone buttons at the bottom **filter** and stay chosen; hidden with fewer than 2 zones, scroll sideways above 3.

| State | Shown |
|---|---|
| Loading | 12 grey tiles, no touch (T2) |
| Empty | `hh_tables_empty` |
| Offline | banner, last plan with its time (T3). Tables open; drafts can be made |
| FDM down | banner; everything opens |
| Training | violet, banner (T4); consultation only |
| Error | text of the code in place of the grid, Réessayer |

## 5. Menu, options, note

**M1.** Left rail 96 dp: categories, 56 dp each, scrolls, about 10 visible; chosen one in Brume. Last category kept per table visit, else the first.
Grid 2 columns, tile about 120×80 (`MenuItemButton`): name on 2 lines, code left, price right, quantity of the draft in a Brume badge. Sold out: greyed, amber tag, a tap only shows
the toast. Then the **last-added strip** (64 dp): quantity, name, code, category, −, +, note; hidden until something is added; it follows the last line touched. − at 1 removes the line.
Footer: Commande with the estimate (opens the order), Vérifier · n art. (hidden without a draft; Commande then takes the full width).
No sum is computed in Kotlin: `estimate_cents` + `total_cents` comes from the core.

**M2 Search.** Magnifier → field with the system keyboard. Local: code prefix first, then name without accents (fr, zh, name). A tap adds and keeps the list. None: `hh_menu_search_none`.

**M3 Options.** Opens only for a product with groups. Bottom sheet, at most 640 dp, groups scroll, options 2 columns of 56 dp. Rules of `ModifierPicks`:
max 1 = single choice, else each tap adds one; a chosen option shows a 48 dp − when it repeats. Groups with a minimum first. Missing groups say so in amber; Ajouter is
disabled until valid. No computed total.
**M4 Note.** From strip or line. Quick notes as 48 dp chips (tap adds, tap again removes), then the field; the keyboard opens only on a tap in it. 60 characters, CP858 only: other characters are
refused while typing and `hh_note_latin` turns amber. Valider also accepts an empty note.

States: no menu yet: grey tiles; cached and offline: full use, `hh_menu_refresh_failed`; empty category: `hh_menu_empty`. `MenuChanged` while open: refresh in place, never move the scroll.

## 6. Order and sending

`OrderLineItem` row, at least 56 dp: mark, quantity, name, `code · category · options · note`, amount. Draft: amber band; sent: ✓.

| Frame | When | Footer |
|---|---|---|
| O1 | draft not empty | Estimation; Ajouter; **Envoyer · n art.** Sent lines folded in one row. No bill, no payment before it is sent |
| O2 | no draft, order open | Total; Ajouter, Addition; **Payer**. With `paid_cents` > 0: `hh_order_card_paid` and `hh_order_due` lines |
| O3 | `can_charge` false | Addition and Payer disabled with `hh_reserved_role`; **Ajouter** |
| O4 | `busy` set | banner (`hh_order_on_till`, `hh_order_paying_elsewhere`, `hh_order_payment_unknown`); all disabled. Own unknown payment: opens C6 |
| – | provider `none` | Payer disabled, `hh_order_payments_off`; **Ajouter** is not Volt |

Tapping a draft line opens −, +, Note, Supprimer under it; newest open by default. Supprimer acts at once. Tout retirer asks (`ConfirmDialog`, red button).
Tapping a sent line does nothing. Empty: `hh_order_empty`. Loading: 4 grey rows, footer disabled.

| Send result | Behaviour |
|---|---|
| Running (E1) | lines and buttons locked, `hh_send_working`; back allowed, the send continues |
| Signed + `Printed` | T1 with toast (E2). `NothingToPrint`: `hh_send_done_no_slip` |
| Signed + `NoPrinter` / `Failed` | stays; amber box `hh_send_no_printer` / `hh_send_slip_failed`, button Compris |
| `Unconfirmed` (E3) | draft locked, resent by the core. Renvoyer = now. Modifier la commande only unlocks when the till says `unknown`, else `hh_send_unlock_refused` |
| `Pending` (E4) | the lines are on the till, the draft is empty; header `hh_order_on_pos`, no ✓. Renvoyer = `draft_send` |
| Error | red text above the footer, draft kept and editable. `product_sold_out`: menu refreshed, sold-out draft lines tagged |

A draft survives a lock, a restart and another person's login on the same device.

## 7. Bill

Addition → A1 full screen (`hh_bill_working`, then `hh_bill_printing`), no button; done → T1 with toast. When `pre_bill_printed` is already true: sheet A2, because each print signs a new event.
Printer problem: K2 layout with the printer text. `Pending`/`fdm`: red text on O2, button free again. Slip outcomes as for sending.

## 8. Payment and ticket

**C1.** Table, amount 44 sp, number of articles. Encaisser: `payment_start` → `payment_launch` → activity. `amount_changed`: stays on C1 with the new amount and the red text; a new tap is needed.
Offline here: `hh_err_offline`, Réessayer or Fermer (Fermer = `payment_give_up`).

| `PaymentStep` | Frame | Buttons |
|---|---|---|
| (before `ReadyToLaunch`), `ReadyToLaunch` | C2 | none; launches by itself, once |
| `InPaymentApp` | C3, seen for an instant | none |
| `NeedsRecovery` | C4 | none; `payment_recover` by itself |
| `Reporting` | C4 layout, `hh_pay_reporting*` | Continuer le service after 10 s |
| `WaitingForSale` | C7 | Continuer le service (secondary) |
| `Signed` | K1 | see below |
| `Remaining` | C8 | Fermer, **Encaisser** the rest → same path as C1 |
| `Declined`, `Cancelled`, `NotCharged` | C5 with its title, reason and "Rien n'a été débité" | Fermer, **Réessayer** → C1 |
| `Unknown` | C6 | Fermer, **Vérifier** = `payment_recover` |
| `FinishAtTill` | C9; `payment_conflict` uses its own text | Fermer |

**C6** is the most important screen: title "Ne pas encaisser à nouveau", red box, long vibration. Vérifier only asks the payment app; it never charges. After Fermer the
table stays red "À vérifier", its order stays locked, and the banner and S1 lead back. C7 and `Reporting` say the same sentence.

**K1.** Prints by itself (`hh_ticket_printing`, then `hh_ticket_done`), back to T1 after 3 s or on Terminer. **K2** paper, cover, heat: Imprimer; Plus tard keeps the job and the banner.
Check the printer before the first byte: only then may a failure be reported as "nothing came out". **K3** `Unsure`: two equal outlined buttons, no default, no Volt, no way round it;
a wrong "no" prints the VAT ticket twice. A bill uses `hh_ticket_unsure_bill_title`.

**S1 Account sheet.** Name, language, POS, FDM, printer, payment, unfinished payments (→ their screen), device name, serial, version. Verrouiller. Détacher du POS: managers only, asks first;
refused with `hh_account_forget_blocked`.

## 9. The till: Config, "Terminaux serveur" (R1, R2)

1920×1080, components of `SettingsParts.kt`: `Panel`, `PanelTitle`, `PanelText`, `SegmentedControl`, `StatusPill`, `ActionButton`. Buttons at least 56 dp. Managers only.

- **Left, switch.** `hht_switch`; address when listening, `hht_not_listening` otherwise. Turning off asks; a refusal shows `hht_off_refused_*`.
- **Left, payment.** Désactivé · Worldline; Simulateur only when `simulator_build`. Worldline shows the amber box; until J'accepte l'essai is tapped handhelds cannot charge.
  Choosing another provider clears the acceptance.
- **Right, devices.** Name, serial ("saisi à la main" when typed), date, online (seen under 60 s ago) or last seen, Retirer → `ConfirmDialog` red. Revoked ones hidden behind `hht_devices_show_revoked`.
- **Relier un terminal** (Volt; disabled when off or at 5): name (`TextKeyboard`, up to 24 characters) → R2: QR at least 400 dp, black on white with its quiet zone, countdown. Annuler or leaving cancels the code. Expired: QR removed, Nouveau code.
  Poll `status()` every 2 s; a new device closes the dialog with `hht_pair_done`.
- Loading: grey panels. Error: text and Réessayer inside its panel. Simulator build: cyan banner `hht_simulator_banner`.

## 10. For the coordinator

**Placeholders.** Values are strings, in this order. Amounts are formatted by Kotlin from cents.

| Key | %1$s, %2$s, %3$s |
|---|---|
| `hh_err_pin_locked` | seconds |
| `hh_err_table_in_use_on_till` | table |
| `hh_err_amount_changed` | amount |
| `hh_err_product_unavailable` | product |
| `hh_err_modifier_count` | group, min, max |
| `hh_err_payment_declined` | reason, the payment app's own text |

A missing parameter, or an unknown code, falls back to `hh_err_internal`. Raw details go to the log. Keys ending in `_one` / `_other` pick by count.

**Added when the app was built** (the core as built has more codes than 2.6): `hh_err_payment_declined`, `hh_err_payment_state`, `hh_err_draft_empty`,
`hh_err_not_paired`, `hh_err_login_required`; `hh_bill_no_printer` and `hh_bill_slip_failed` for a bill that also sent lines to the kitchen;
`hh_status_no_paper`, `hh_status_cover_open`, `hh_status_overheated`, `hh_status_payment_missing` for the account sheet.
`hh_pair_working` lost its placeholder: the name of the till is only known once paired. `scripts/handheld/check_strings.py` fails when a code has no text.

**Local codes proposed** (2.6 names none): `offline`, `qr_invalid`, `qr_version`, `draft_locked`, `payment_open`, `payment_app_missing`, `print_no_paper`,
`print_cover_open`, `print_overheated`, `print_unavailable`, `storage`.

**Gaps in the frozen contracts**, most important first:

1. A lost answer in `payment_start` leaves state `Requested`, which has no `PaymentStep`; Kotlin does not get the `reference` it needs for `payment_give_up`. Proposed: step `Requested`, and `payment_start` reuses the open reference of that order.
2. `PrintJob` has no table or amount, so after a restart K3 cannot say which ticket it means. Proposed: `table`, `amount_cents`.
3. `Reporting` does not tell approved from declined. The screen therefore always warns not to charge again.
4. `quick_notes` are French only, and notes must be CP858: a Chinese reader sees French chips and cannot type Chinese. The till has the Chinese of its nine default notes (`slip_chinese.rs`). Proposed: `Vec<Names>`; the French text is what is sent.
5. `TablesView` does not say which tables have a draft. Calling `draft()` per table works; a `draft_count` is cleaner.
6. A pending order has no route of its own: E4 relies on `draft_send` accepting an empty draft and sending `lines: []`. WP5 must confirm it.
7. `OrderLineView` has only one `name`, no code, category or Chinese. The app looks up `product_id` in the cached menu; a weighed, open-price or removed product falls back to `name`.
8. `ChangesReply` carries no FDM or training flag, so `Link` needs a `/status` poll. `fdm_connected` is display only: it never disables a button.
9. `staff_id` changes at each till start, so the language cannot be kept per person; it is kept per device.
10. `StaffMember` does not say who has no PIN; the refusal comes after 4 digits.
11. `set_enabled(false)` has no codes for its two refusals. Proposed: `handheld_payment_open`, `handheld_sign_pending`. `PairingView` has no fields defined and nothing announces a completed pairing, hence the poll.
12. The app name "Pili Service" is a placeholder for the owner to confirm.

**Not checked:** reading in dim light, thumb reach, camera, printer and the payment app on a real V3H. The mock-ups use Inter and WenQuanYi in place of Noto Sans; line breaks may differ slightly.
The Chinese texts reuse the till's wording where it exists; a native reader should check the new ones.
