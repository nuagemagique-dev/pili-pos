# What the automatic tests prove, and what a real device must still show

No Epson printer, card terminal or checkout scale has been connected to the till yet (2026-12-26). The tests run against
simulated devices written from the same documentation as the drivers: a misreading of that documentation passes them. This page
is the list to go through the day a real device is there. `RUNBOOK_D3PRO.md` has the bench procedure, `DOSSIER_EVIDENCE.md`
the evidence rows (EV-15 printer, EV-22 and EV-25 scale).

Mark a line with the date, the model and its firmware when it has been seen on the real device.

## Receipt printer (Epson TM-m30III)

Proven by tests:

- Every paper of the till, at 80 and 58 mm, is a sequence of known ESC/POS commands with one cut at the end, and its QR code
  is the signed `verificationUrl` (`crates/pos-engine/tests/paper_bytes.rs`).
- The paper says what was signed (`printed_equals_signed.rs`, `copies_as_printed.rs`).
- Paper out, cover open, a silent printer, a printer unplugged during a job, and the way in (TLS, ePOS-Print, raw) are
  handled (`copies_as_printed.rs`, `pos-print/src/transport.rs`, `pos-printer-mock/tests/encrypted_printing.rs`).

To check on the printer:

- [ ] The printer as delivered (« Secure Printing » on) prints a sale without any change of its settings; note the port used
      (9143, 443 or 9100).
- [ ] The same with « Secure Printing » off.
- [ ] A phone reads the QR code of a ticket, a copy and a refund, at 80 mm and at 58 mm.
- [ ] Accents, the euro sign and the columns are right on a ticket, an invoice, an X and a Z.
- [ ] A kitchen slip in Chinese prints Chinese characters, in `chinese` and in `both`.
- [ ] The cut falls after the last line; the VAT ticket is readable and not cut short.
- [ ] The cash drawer opens once on a cash sale, on « Ouvrir le tiroir » and on a cash movement.
- [ ] Paper taken out before a sale, then during a long Z: the till says so, and the copy prints once paper is back.
- [ ] Cover opened, then network cable pulled, during a print: same.
- [ ] Printer switched off and on again: the next ticket prints without restarting the till.
- [ ] The barcode of a gift voucher is read by a scanner.

## Card terminal (CCV or Worldline)

Proven by tests, on each of the three drivers (`crates/pos-engine/tests/eft_drivers.rs`, `eft_payments.rs`):

- An approved card is signed with its type, brand and reference; a refused or cancelled one is never signed.
- A busy terminal charges nothing. A lost answer, even with the till restarted in between, blocks that order until the
  terminal has answered; the card is charged once and the sale signed once.

To check on the terminal, with a test card or small amounts refunded afterwards:

- [ ] The driver itself. `ccv_opi` has never met a real terminal and is refused without `accept_unvalidated_driver`.
- [ ] Bancontact, Visa and Mastercard, debit and credit, chip and contactless: type and brand on the ticket and in the
      signed request.
- [ ] Meal voucher cards (Edenred, Pluxee, Monizze): signed as a meal voucher. The test compares the brand with an exact name;
      the names a terminal really sends have to be read here.
- [ ] A refused card, a card taken out too early, a wrong PIN.
- [ ] « Annuler » on the terminal, then from the till, before and after the card is presented.
- [ ] Network of the terminal cut during a charge, before and after the approval; then « Vérifier ».
- [ ] The app closed during a charge, then opened again.
- [ ] No card presented until the terminal gives up.
- [ ] The day's total of the terminal equals the card total of the Z.

## Checkout scale

Proven by tests: the protocol, the weighing, its line, its refund and the refusals (`crates/pos-engine/tests/scale.rs`,
`uc4112_weighed_product`), against a simulated scale over TCP.

To check on the scale: the connection (serial or network), the software check values, the rounding rule and 200 weighings
(EV-22, EV-25; `docs/android/dossier/BALANCE_FR.md`).

## Not offered by the till, so not tested as such

- **A menu that mixes VAT rates** (UC280): the till signs a menu as one product at one rate. Correct for food only; a menu
  with alcohol in its price must not be put on sale.
- **A refund and new items on one ticket** (M112A): the till makes two tickets, M112B.
- **Half a bottle on each of two bills** (UC4103bis): a unit stays whole on one bill; two people can share one ticket with
  two payments.

## Devices that change their address

Proven by tests: each device moves, two printers swap their addresses, a stranger is never taken by itself, and a wrong FDM
never sees the token (`crates/pos-engine/tests/network_devices.rs`), on simulated devices.

To check, by giving each device another address on the router:

- [ ] Epson TM-m30III: answers its serial number (`GS I 68`), « Secure Printing » on and off, and prints nothing while looked for.
- [ ] Two Epson printers have different serial numbers and certificates.
- [ ] Sunmi NT311: says who it is, or else is offered.
- [ ] CCV terminal: answers `RepeatLastMessage` with its `TerminalID`, also after a restart, and charges nothing.
- [ ] Scale behind a serial-to-Ethernet adapter: found and offered. Many adapters ship with a fixed address: note it.
- [ ] Pili FDM: found by its announcement, by cable and by Wi-Fi, from the D3 PRO on Wi-Fi and by cable.
- [ ] An office printer and a television on the same network do nothing visible during a search.
- [ ] Router switched off and on during service: every light is green again without touching anything; note how long it takes.
