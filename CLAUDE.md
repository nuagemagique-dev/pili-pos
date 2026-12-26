# CLAUDE.md - POS SCE 2.0 MVP (Tauri + Rust)

## Project Identity

**Name:** pili-pos  
**Purpose:** Point-of-Sale terminal application for Belgian HoReCa restaurants, certified SCE 2.0 compliant. First deployment target: Tokyo Sushi Bar (Liège - French-language region, tickets in FR).  
**License:** Proprietary (nuagemagique.dev)  
**Author:** Bruno - backend developer, Go/TypeScript/Rust stack, Brussels

**Certification v1 (user decision 2026-10-18, INT-D41):** only `pili-pos-android` 1.0.0 (dossier `docs/android/dossier`) is submitted. The Linux product (Tauri shell, `ui/`, `deploy/`, `docs/SUBMISSION_ARTIFACTS`) stays in the repository and keeps building and passing (shared engine, parity checks), but it is not submitted and nothing in the Android dossier depends on it. The Android freeze tag is `android-v1.0.0-rc3` (local, never pushed); the record is `docs/android/ANDROID_FREEZE.md`.

**Version numbers (owner's decision 2026-12-26, VER-D1):** every build before the certification freeze is 0.1.x (Android: `android/rust/pos-ffi/Cargo.toml`, the patch goes up at each installed build; Linux: 0.1.0). 1.0.x is kept for the version frozen for the certification. The Android versionCode is `20000 + MAJOR * 10000 + MINOR * 100 + PATCH`.

To submit the Linux product one day, read `src-tauri/LINUX_RELEASE_GAP.md` (what changed for the Android-only filing and what Linux still lacks).

---

## Architecture Overview

This is a **Tauri v2 desktop application** running on Linux (Debian minimal + Cage Wayland compositor in kiosk mode) on a POS touchscreen terminal (Penetek A3216 M82 or Advantech USC-360J, Intel J6412, x86_64).

```
┌─────────────────────────────────────────────────┐
│                 TAURI v2 APP                     │
│  ┌───────────────────────────────────────────┐  │
│  │         Frontend (TypeScript/HTML)         │  │
│  │  - Touch-optimized POS UI                 │  │
│  │  - Menu grid, order builder, checkout     │  │
│  │  - Receipt preview                        │  │
│  └──────────────┬────────────────────────────┘  │
│                 │ Tauri IPC (invoke)             │
│  ┌──────────────▼────────────────────────────┐  │
│  │  Rust (src-tauri shell + 5 core crates)    │  │
│  │  pos-engine   → fiscal engine, no Tauri    │  │
│  │  pos-core     → business logic, state      │  │
│  │  pos-fiscal   → SCE 2.0 protocol, FDM comm │  │
│  │  pos-print    → ESC/POS thermal printing   │  │
│  │  pos-db       → SQLite persistence         │  │
│  └──────┬──────────┬──────────┬──────────────┘  │
│         │          │          │                   │
│    ┌────▼───┐ ┌────▼───┐ ┌───▼────┐            │
│    │ SQLite │ │  FDM   │ │Printer │            │
│    │ local  │ │ (LAN)  │ │(USB/   │            │
│    │  DB    │ │GraphQL │ │ LAN)   │            │
│    └────────┘ └────────┘ └────────┘            │
└─────────────────────────────────────────────────┘
```

### Engine and shell

The fiscal core is Tauri-free and lives in `crates/pos-engine`; `src-tauri` is a thin shell around it.

- **`crates/pos-engine`** - the engine: `commands/` (every `do_*` function: checkout, signing, refund, reports, online orders, settings), `state.rs` (`AppState`), `engine.rs` (`Engine::open(EngineConfig)`: opens the database under an exclusive `engine.lock`, migrates, recovers, loads the configuration), `background.rs` (`start_background`: automatic Z, mail outbox, presence worker, idle lock, FDM status monitor, pili-api poller and outbox; `shutdown`), `events.rs` (`EngineEvent`, `EventSink`), `install.rs` (`init_db`, `check_config`). It has no platform conditional compilation: platform differences are `EngineConfig` inputs (paths, configuration source, `SoftwareIdentity`, `HttpTls`, optional device id and support program).
- **`src-tauri`** - the shell: `main.rs` (CLI, logging, window, health check on `127.0.0.1:9999`, builds the `EngineConfig`), `ipc/` (one `#[tauri::command]` wrapper per command, a single call into `pos_engine::commands`), `events.rs` (`TauriEventSink`), `cli.rs`, `paths.rs`. The configuration is resolved from `PILI_POS_CONFIG`, else `/etc/pili-pos/pos.json`, else the development defaults. A database migrated by a newer build is refused at start; `PILI_POS_ALLOW_NEWER_DB=1` (`EngineConfig.allow_newer_db`, Linux only, logged as an error) opens it after a rollback (`deploy/UPDATE-STRATEGY.md`).
- **`posSwVersion`** is a value the shell passes at start (`EngineConfig.identity`); on Linux it is `pili-pos/` plus the workspace version (`pili-pos/0.1.0` before the certification), returned by `get_settings` and shown on the login screen (AM Art. 47).
- **UI rules owned by the engine** (P1b): the event P when an order is left (`commands/session.rs`: `do_leave_order`, `do_set_active_order`, `do_lock_session`), the clock-in at login (presence worker) and the clock-out at end of shift (`do_end_shift`, `commands/social.rs`), the 15 minute idle lock (`EngineTimers.idle_lock`, `do_user_activity`) and the FDM status polling and classification (`commands/fdm_monitor.rs`, event `fdm-status`). The Vue stores (`auth.ts`, `order.ts`, `fdm.ts`), `App.vue` and the router guard only call these commands and listen to the events; `docs/android/ENGINE.md` section 7 lists them.
- **`crates/pos-engine-testkit`** - the test harness (`publish = false`): in-memory state, FDM and pili-api mocks, UC fixture loader. It is a dev-dependency of `pos-engine` and of the stand-alone `pos-accounting` only, and is not part of the certified binary.
- **`crates/pos-accounting`** - `pili-accounting`, the accountant export (`publish = false`): a command line tool that reads a COPY of `pos.db` read-only (signed N, I, F, R events and Z reports only), checks every closed booking period against its Z and writes CSV files plus a balanced daily journal. Outside the certified binary: no shipped crate depends on it and it depends on no POS crate at run time (`tests/isolation.rs`). See `crates/pos-accounting/README.md` and `docs/internal/design/EXPORT_COMPTABLE_FR.md`.
- Integration tests live in `crates/pos-engine/tests` (the `spf_e2e_*`, `hubrise_*`, `access_control` targets, ...). `scripts/android/check_ipc_wrappers.py` checks that every wrapper stays a single engine call; `docs/android/ENGINE.md` documents the engine for the Android port.

---

## Technology Stack

### Backend (Rust)
- **Tauri v2** - app framework, IPC, window management
- **SQLite** via `rusqlite` - local database (NOT PostgreSQL - too heavy for embedded)
- **GraphQL client** - `graphql_client` + `reqwest` for FDM communication
- **ESC/POS** - raw binary thermal printer commands via serial/USB/TCP
- **QR code** - `qrcode` crate for fiscal ticket QR codes
- **JSON serialization** - `serde` + `serde_json` for fiscal event archival
- **FDM response check** - `pos-fiscal::response_check` refuses any sign response that does not echo its request (identity, operation, label, N shortSignature = SHA-1 of digitalSignature). The ECDSA signature is stored, not verified (the POS has no FDM public key).
- **ASCII text to the FDM** - every string of an FDM input (`pos-fiscal/src/inputs.rs`) is serialized through `pos_fiscal::text::fdm_text` (`serialize_with`): accents folded (`Crème brûlée` → `Creme brulee`, `œ` → `oe`), typographic punctuation replaced, other scripts are transliterated with `deunicode` (Chinese in pinyin without tones, `餃子` → `Jiao Zi`, Bruno's choice 2026-12-16), and only what has no transliteration becomes `?`. `FiscalTicket::from_sign_result` folds the line descriptions, payment methods, card brands and operator the same way, so the paper shows what was signed. Reason: the SPF verification tool (`gks-tools-dev`) hashes accents as they are while the FDM description v1.4 §2.4.1 escapes them; until the SPF answers (question to Jo, 2026-12-16), no non-ASCII text reaches the FDM. New input fields get the same attribute; `tests/fdm_ascii_text.rs` checks the wire, the archive and the receipt.
- **Chrono** - `chrono` for timestamp handling

### Frontend (Vue 3 + TypeScript)
- **Vue 3** - Composition API, `<script setup lang="ts">` exclusively
- **Vue Router** - hash mode (no server needed, single-page kiosk)
- **Pinia** - state management (orders, current user, FDM status)
- **Tauri IPC** via `@tauri-apps/api` - all business logic stays in Rust, Vue only handles UI
- **CSS** - scoped styles in SFCs + CSS custom properties in `tokens.css` for theming. No Tailwind, no UI framework.
- **Vite+** (`vite-plus`, the `vp` CLI) - bundler, formatter (oxfmt), type-aware linter (oxlint) and unit tests (vitest) in one toolchain, set up in `ui/vite.config.ts` like the sibling Pili frontends. `cd ui && npm run check` is the gate (format, lint, types, Vite+ pin); `npm test` runs the unit tests (`src/**/*.test.ts`, `scripts/**/*.test.ts`); the pre-commit hook (`ui/.vite-hooks/pre-commit`, installed by `npm ci` through `prepare`) runs `vp staged` on staged `ui/` files. Set `VP_GIT_HOOKS=0` where no hook should be installed (CI, Docker builds).
- Touch-first: large buttons (min 48x48px), no hover states, high contrast
- **CSS Grid/Flexbox** - responsive touch layout for 15.6" 1920x1080

### Target OS
- Debian 13 minimal (no desktop environment)
- Cage compositor (Wayland kiosk mode) - auto-starts Tauri app fullscreen
- x86_64 architecture (Intel J6412)

---

## SCE 2.0 Fiscal Compliance - CRITICAL REQUIREMENTS

Reference documents (in the `docs/` directory) - these are the **official SPF Finances specifications and certification test scenarios**. Read the relevant ones before implementing `pos-fiscal`.

Each `.md` file is a 1:1 text extraction (via `pdftotext -layout`) of the corresponding PDF. **Open the `.md` for fast text search and grep; open the matching PDF under `docs/original_pdfs/` for diagrams, screenshots, and exact visual layout.** Every `.md` links to its source PDF at the top.

**Core specifications:**
- `docs/20260417_DESCRIPTIONDETAILLEES_POS_FR_2.2.md` - **POS detailed description v2.2** (FR). Complete POS technical spec: GraphQL schema, mutations, types, enums, input objects, event types, VAT codes, ticket requirements, communication rules, digital signature.
- `docs/20260417_DESCRIPTION DETAILLEE FDM_am_29_04_2024_FR_1.4.md` - **FDM detailed description v1.4** (FR). FDM spec: hardware requirements, QR code encoding algorithm, enriched JSON structure, behaviour on POS↔FDM link.
- `docs/20260209_ADDENDUM_1_DESCRIPTIONS DETAILLEES POS_FDM FR_2.1 ES.md` - **Addendum 1** to the POS/FDM detailed descriptions (ES = events/signatures). Always cross-check this when reading the two specs above.
- `docs/FPSFIN_API_PROTOCOL_FDM_FINCLOUD_1.10_20260414.md` - **FPS Finance ↔ FDM cloud API protocol v1.10** (current; v1.09, `docs/FPSFIN_API_PROTOCOL_FDM_FINCLOUD_1.09_20251017_FINAL.md`, is superseded). Describes the mTLS communication between the FDM and the SPF Finances cloud. The POS does NOT speak this protocol directly, but understand the lifecycle (provisioning, daily sync, status reporting) before designing FDM error handling.

**Certification manual & application form** (in `docs/20250307_POS_CERTIFICATION_MANUEAL_FRV1.1/`):
- `20250307_FR - Manuel de certification_POS_V11.md` - main manual (110 p).
- `20250115_Manual_Intro_ToRead_FR.md` - read this first (intro / how to use the manual).
- `20250115_FORMULAIRE DEMANDE_CERTIF_POS-FDM.md` - certification request form.
- `20250115_AnnexePourVosExemples.docx` - annex template for submitting examples (Word doc, no `.md` extraction).
- Embedded copies of earlier UC sets: `20241223_UC_BasicSet_POS_FDM_1.4 (1)/`, `20041223_UC_AdvancedSet_POS_FDM_1.2/` - superseded by the newer UC folders below; kept for reference.

**Test scenarios (use cases the implementation must pass to obtain certification):**
- `docs/20260821_UC_BasicSet_POS_FDM_1.8/` - **Basic Set v1.8** (current; the older `docs/20250916_UC_BasicSet_POS_FDM_1.7/` is superseded, kept for reference) - minimum mandatory flows.
  - Sales: `M110_signSale`, `M111_signSale_Refund`, `M112A/B_signSale_RefundPartial`
  - Orders / pro forma: `M121_signOrder`, `M122_signCostCenterChange`, `M123_signPrebill`
  - Cash drawer: `M130_signMoneyInOut`, `M131_signDrawerOpen`, `M132_signPaymentCorrection`, `M133_signMoneyInOut_DrawerDeclaration`
  - Staff (social): `M140_signWorkIn`, `M141_signWorkOut`
  - Invoicing & copies: `M150_signInvoice`, `M160_signCopy_Sale`, `M161_signCopy_Order`
  - Training mode: `M170_signWorkIn_Training`, `M171/171B_signSale_Training`, `M172_signCopy_Training`
  - FDM queries: `Q100_Status`, `Q110_Status_multi_lang_messages`
  - Test setup: `UC_TestSetup_20240806.md` is no longer in the Basic Set 1.8 folder; use the copy in `docs/20260821_UC_Reports_1.3/` (identical content). Changelog: `CHANGELOG-UC_BasicSet1.8.md`
- `docs/20260821_UC_Reports_1.3/` - **Reports v1.3** (repackaged 2026-08-21; the older `docs/20250916_UC_Reports_1.3/` is superseded) - X/Z report scenarios.
  - `M180_signReportTurnoverX`, `M181_signReportTurnoverZ`, `M182_signReportUserX`, `M183_signReportUserZ`, `M184_signReportTurnoverZUserZ`
  - `InputReport/` - input fixtures, `Scenario Reports.md` - full scenario doc (⚠️ source PDF is diagram-only - open the PDF for the flow charts), changelog: `CHANGELOG-UC_ReportsBasicSet1.3.md`
- `docs/20260821_UC_AdvancedSet_POS_FDM_1.6/` - **Advanced Set v1.6** (current; the older `docs/20250923_UC_AdvancedSet_POS_FDM_1.5/` is superseded, kept for reference) - optional/advanced flows (out of MVP scope, but the data model must not preclude them). Covers: composite products, price changes, rounding, table split/merge, MPV/SPV vouchers, foreign currency & tips, customer accounts, cost-center changes, advance payments / deposits, weighted products, GTIN, supplements, credit notes, etc. `UC200…UC4123`. Changelog: `CHANGELOG-UC_AdvancedSet_1.6.md`.

**Legislation** (in `docs/legislation/`, French text from Justel and the Moniteur belge): the AM of 29 April 2024 on the technical aspects of certification (authoritative for ticket wording, report contents and the automatic Z), the AR of 30 December 2009 on the cash register system (consolidated), and the AR of 25 May 2026 amending it (in force 1 July 2026).

**Design guide:**
- `docs/UX-DESIGN-GUIDE.md` - **Read before implementing Vue components.** Touch POS UX principles, layout specs, color tokens, button sizes, feedback patterns, anti-patterns, payment flow design.
- `docs/BRAND.md` - the Pili brand (logo, colours and their meaning, typography, tone). Colours are CSS tokens in `ui/src/styles/tokens.css`; every staff screen starts with `AppHeader.vue`.

**Certification procedure (2026):** `docs/20260903_Intro_certification_procédure.md` (7 steps, required documents, `Report_Testing` folder). Submission runbook: `docs/internal/ASSEMBLAGE_FINAL_FR.md`.

**Original PDFs:** all SPF Finances PDFs are preserved under `docs/original_pdfs/` (mirroring the subfolder structure above). Every `.md` links back to its source PDF in its header.

**Source (official):** https://www.systemedecaisseenregistreuse.be/fr/sce-20-0

**MVP-relevant test scenarios (Tokyo Sushi Bar dine-in only):** focus first on `M110`, `M121`, `M123`, `M130`, `M131`, `M140`, `M141`, `M160`, `M170`–`M172`, `Q100`, and the Z-report `M181`. The Advanced Set can be deferred until post-certification.

### Event Types
The POS must support 8 event types sent to the FDM:
| Code | Type | Description |
|------|------|-------------|
| N | Normal Sale | Standard dine-in transaction |
| P | Pro Forma | Table/order in progress (open tab) |
| T | Training | Training mode (not counted fiscally) |
| C | Copy | Reprint of a previous ticket |
| I | Invoice | Formal invoice generation |
| F | Financial | Cash in/out, tips, discounts |
| S | Social | Staff presence registration (ONSS) |
| R | Report | Z-report, X-report |

### VAT Codes
| Code | Rate | Description |
|------|------|-------------|
| A | 21% | Beverages (alcohol, soft drinks) |
| B | 12% | Restaurant services (dine-in food) |
| C | 6% | Takeaway food |
| D | 0% | Exempt |
| X | N/A | Out of scope |

### POS ↔ FDM Communication
- Protocol: **GraphQL** (mutations sent by POS to FDM)
- Transport: HTTP over LAN (WiFi or RJ45 to FDM device)
- FDM: module2 (PRACSYS, SCE 2.0 certified); test machine uses the module2 online simulator (docs/internal/LIVE_FDM_MODULE2.md)
- The POS **NEVER** communicates directly with SPF Finances - that's the FDM's job
- FDM returns: ECDSA secp256r1 signature + control data (fdmId, fdmDateTime, eventLabel, counters, shortSignature)
- `fdm_id` in `pos.json` (optional) pins the FDM: a sign answer from another `fdmId` is refused and never archived. `fdm_simulator: true` (test machine only) accepts the simulator's placeholder signatures (`dummy_...`), and only from `fdm.module2.be` or a local address; off, they are refused (`make_dev_bundle.sh` adds it with `PILI_BUNDLE_FDM_SIMULATOR=1`).
- A key conflict ("same key fields ... already processed", either half, `pos_fiscal::fdm_client::is_key_conflict`) is an unknown outcome: the number is kept and the same request is sent again.
- A sign request the FDM refuses again and again with the same codes (not known to mean "not signed") blocks signing. After 3 identical refusals in a row a manager (PIN) can close it (`close_refused_sign_request`, `commands/signing.rs`): the request is sent once more, closed `refused` only on the same refusal, every closure in append-only `pending_sign_closures` (migration 105); a lost or mismatched answer is never closable (`sign_request_not_closable`).
- A manual Z on a booking period without any event is refused (`z_report_empty`).

### POS Identification
- `posId`: 14 characters, unique identifier for this POS installation
- `terminalId`: identifies the physical terminal
- `deviceId`: identifies the device
- `userId`: INSZ number (11 digits) of the operator, or `00000000029` for robot/automated user

### Fiscal Ticket Requirements
Every dine-in ticket must include:
- Restaurant name, address, VAT number
- Date/time of transaction
- Line items with quantities, descriptions, unit prices
- VAT breakdown per rate (A/B/C/D)
- Control data from FDM response:
  - `fdmId`
  - `fdmDateTime`
  - `eventLabel`
  - Counter values
  - `shortSignature`
  - Footer text
- QR code: Model 2, ECC M, from the 38-character URL provided by FDM. The spec names 25x25, but that can't hold the mixed-case URL; the encoder uses version 3 (29x29), decided 2026-09-27 (see `docs/internal/PLAN_SPF_PACKAGE_2026-09.md` §3)

### Critical Behavioral Rules
1. **POS MUST block** if FDM is disconnected - no transactions without FDM
2. **Sequential numbering** - ticket numbers must be strictly sequential, no gaps
3. **JSON archival** - every fiscal event must be archived as raw JSON locally in SQLite
4. **No deletion** - fiscal records can NEVER be deleted or modified
5. **Training mode** - must be visually distinct (different colors, "TRAINING" watermark)

---

## Workspace Structure

```
pili-pos/
├── Cargo.toml                  # Workspace root
├── CLAUDE.md                   # This file
├── src-tauri/
│   ├── Cargo.toml              # Tauri app crate
│   ├── src/
│   │   ├── main.rs             # Tauri entry point: CLI, logging, window, health check, EngineConfig
│   │   ├── lib.rs              # Library facade (cli, events, ipc, paths)
│   │   ├── ipc/                # Tauri command wrappers (one call into pos-engine each, 188 in all, every one in every build)
│   │   ├── events.rs           # TauriEventSink (engine events to the webview)
│   │   ├── cli.rs              # --version, --init-db, --check-config
│   │   └── paths.rs            # Linux install paths
│   ├── tauri.conf.json
│   └── icons/
├── crates/
│   ├── pos-engine/             # Tauri-free engine
│   │   ├── src/                # commands/, engine.rs, state.rs, background.rs, events.rs, install.rs, badge_key.rs
│   │   └── tests/              # integration tests (spf_e2e_*, hubrise_*, access_control, ...)
│   ├── pos-engine-testkit/     # Test harness (publish = false, outside the certified binary)
│   ├── pos-core/               # Domain types, no I/O
│   │   └── src/                # lib.rs, order.rs, menu.rs, vat.rs, user.rs, money.rs, config.rs, table.rs, table_plan.rs
│   ├── pos-fiscal/             # SCE 2.0 protocol: FDM client, events, signatures, tickets, archive
│   │   └── src/                # event.rs, inputs.rs, fdm_client.rs, fdm_tls.rs, http_tls.rs, signature.rs,
│   │                           # canonical.rs, response.rs, response_check.rs, ticket.rs, archive.rs, counter.rs,
│   │                           # identity.rs, payment.rs, price_change.rs, report_totals.rs, types.rs, qr.rs
│   ├── pos-print/              # ESC/POS rendering and transport
│   │   └── src/                # escpos.rs, receipt.rs, report.rs, kitchen_ticket.rs, bar_ticket.rs,
│   │                           # customer_slip.rs, labels.rs, render.rs, drawer.rs, transport.rs
│   ├── pos-db/                 # SQLite schema, migrations, typed queries
│   │   └── src/                # schema.rs, schema_catalog.rs, schema_eft.rs, schema_hubrise.rs, schema_takeaway.rs,
│   │                           # schema_zones.rs, schema_favourites.rs, schema_menu_sync.rs, migrate.rs,
│   │       └── queries/        # orders, menu, fiscal, users, reports, shifts, eft, booking, deliveries,
│   │                           # integrations, pending_signs, price_changes, prints, table_plan, covers, favourites,
│   │                           # takeaway, till_discounts
│   ├── pos-eft/                # Linked card terminal (Worldline, CCV cloud, CCV OPI drivers, scripted terminal)
│   ├── pos-eft-mock/           # Mock card terminal for development and tests (publish = false)
│   ├── pos-eft-probe/          # Bench tool: check a real terminal before a go-live
│   ├── pos-catalog/            # Neutral catalog shape: the export to pili-api (apply and adoption kept for tests and old data)
│   ├── pos-pili-api/           # pili-api client: order pull, status and sold-out outbox, catalog export, two-way menu sync
│   ├── pos-pili-api-mock/      # Fake pili-api (contract v1 + /mock control API), in-process and stand-alone (publish = false)
│   ├── pos-hubrise/            # Online orders, local only: resolution against the menu, local queues, switch
│   ├── pos-hubrise-types/      # Order types (HubRise shape, kept by pili-api's contract)
│   ├── pos-hubrise-mock/       # Test support: order builders, seed catalog (and an old HubRise mock server)
│   ├── pos-mail/               # Digital ticket by e-mail (Scaleway TEM), outbox
│   ├── pos-export/             # Nightly encrypted export of an installation
│   ├── pos-export-mock/        # Test receiver of the nightly export
│   ├── pos-scale/              # Checkout scale: Bizerba Dialog 06 protocol (no I/O) and its TCP driver
│   ├── pos-scale-mock/         # Mock scale speaking Dialog 06 over TCP for development and tests (publish = false)
│   ├── pos-peppol/             # Belgian Peppol B2B invoices (UBL), in every build
│   ├── pos-fdm-mock/           # Mock FDM (SCE 2.0 GraphQL) and mock TEM
│   └── pos-printer-mock/       # Network thermal printer mock
└── ui/
    ├── index.html              # Vite+ entry point
    ├── vite.config.ts          # build, fmt, lint, staged and test settings (Vite+)
    ├── tsconfig.json
    ├── package.json            # Fonts come from @fontsource packages (Archivo, JetBrains Mono, Noto Sans)
    ├── e2e/                    # Playwright tests
    └── src/
        ├── main.ts             # Vue app bootstrap + router + pinia
        ├── App.vue             # Root component with <RouterView>
        ├── i18n.ts             # vue-i18n setup (fr, en, zh) and shared strings
        ├── i18n-checkout.ts    # Strings of the checkout screen
        ├── i18n-export.ts      # Strings of the export settings
        ├── i18n-reports.ts     # Strings of the reports screen
        ├── i18n-settings.ts    # Strings of the settings screen
        ├── i18n-webshop.ts     # Strings of the online orders screen
        ├── api/
        │   ├── ipc.ts          # Typed Tauri invoke wrappers
        │   └── ipc-modifiers.ts # Wrappers of the option commands (HubRise builds only)
        ├── stores/
        │   ├── order.ts        # Pinia store: current order, cart, lines
        │   ├── menu.ts         # Pinia store: categories, items (loaded from Rust)
        │   ├── auth.ts         # Pinia store: current user, INSZ, role; lock and end of shift go through the engine
        │   ├── fdm.ts          # Pinia store: FDM health as classified by the engine monitor
        │   ├── pos.ts          # Pinia store: POS config, training mode flag
        │   ├── catalogSync.ts  # Pinia store: menu sync status and "Synchroniser le menu" (managers)
        │   ├── eft.ts          # Pinia store: linked card terminal state
        │   ├── integrations.ts # Pinia store: online orders and export switches
        │   ├── delivery.ts     # Pinia store: ticket medium and digital delivery state
        │   ├── webshopOrders.ts # Pinia store: online orders
        │   ├── support.ts      # Pinia store: remote support session
        │   └── toast.ts        # Pinia store: toast notifications
        ├── composables/
        │   └── useOrderChime.ts # Sound alert for a new online order
        ├── utils/              # datetime.ts (Europe/Brussels), format.ts, names.ts, errorMessages.ts, fdmMessages.ts
        ├── router/
        │   └── index.ts        # Vue Router (hash mode)
        ├── views/
        │   ├── LoginView.vue       # INSZ numeric keypad login
        │   ├── TablesView.vue      # Table map / floor plan
        │   ├── OrderView.vue       # Menu grid + cart sidebar (main POS screen)
        │   ├── CheckoutView.vue    # Payment method + FDM call + receipt
        │   ├── ReportsView.vue     # X/Z report screen
        │   ├── SettingsView.vue    # Admin settings
        │   ├── MenuEditorView.vue  # Menu editor (managers): sends the loaded entry as `base`, notice on menu-changed
        │   └── WebshopOrdersView.vue # Online orders (through pili-api)
        ├── components/
        │   ├── AppHeader.vue       # Header bar (status lights, user, navigation)
        │   ├── MenuGrid.vue        # Category tabs + item buttons grid
        │   ├── CategoryTabs.vue    # Horizontal scrollable category tabs
        │   ├── MenuItemButton.vue  # Single menu item touch button
        │   ├── CartSidebar.vue     # Order lines list + totals
        │   ├── OrderLineItem.vue   # Single line in cart (qty, name, price, delete)
        │   ├── ModifierDialog.vue  # Modal for item options
        │   ├── NumPad.vue          # Reusable numeric keypad (INSZ, quantities, cash amount)
        │   ├── EmailKeypad.vue     # Keypad for the customer e-mail address
        │   ├── PinDialog.vue       # Manager PIN prompt
        │   ├── PriceDialog.vue     # Price entry for open-price items
        │   ├── VatSummary.vue      # VAT breakdown table (A/B/C/D)
        │   ├── StatusLights.vue    # FDM, printer, terminal and network indicators
        │   ├── FdmAlerts.vue       # FDM alert messages
        │   ├── EftOverlay.vue      # Card terminal payment overlay
        │   ├── TicketMediumPicker.vue # Paper or digital ticket choice
        │   ├── DeliveryOutcomePanel.vue # Result of the digital ticket delivery
        │   ├── ExportStatusPanel.vue # Nightly export status
        │   ├── HubriseSettings.vue / IntegrationSwitch.vue # Online orders settings (pili-api link, pull, channels)
        │   ├── CatalogSyncPanel.vue # Settings panel "Synchronisation du menu" (managers, whenever pili_api is configured)
        │   ├── OnlineOrdersNavButton.vue # Header shortcut to the online orders
        │   ├── ConfigProblemsBanner.vue / SupportBanner.vue / TrainingBanner.vue # Banners ("TRAINING MODE" when active)
        │   ├── ToastStack.vue      # Toast notifications
        │   └── PiliLogo.vue        # Logo
        ├── types/
        │   └── index.ts            # Shared TS interfaces matching Rust types
        ├── assets/webshop/         # Logos shown on the online orders screen
        └── styles/
            ├── reset.css
            ├── tokens.css          # CSS custom properties (colors, spacing, radii)
            └── global.css          # Base typography, scrollbar, touch overrides
```

---

## Database Schema (SQLite)

```sql
-- Core tables
-- Supported languages
CREATE TABLE languages (
    code TEXT PRIMARY KEY, -- 'zh', 'fr', 'nl', 'en'
    name TEXT NOT NULL,    -- '中文', 'Français', ...
    active INTEGER NOT NULL DEFAULT 1
);

INSERT INTO languages (code, name) VALUES
    ('zh', '中文'),
    ('fr', 'Français'),
    ('nl', 'Nederlands'),
    ('en', 'English');

-- Generic translations table (polymorphic: any entity, any field)
CREATE TABLE translations (
    id INTEGER PRIMARY KEY,
    entity_type TEXT NOT NULL, -- 'category', 'menu_item', 'modifier_group', 'modifier'
    entity_id INTEGER NOT NULL,
    field TEXT NOT NULL,       -- 'name', 'description', etc.
    lang TEXT NOT NULL REFERENCES languages(code),
    value TEXT NOT NULL,
    UNIQUE(entity_type, entity_id, field, lang)
);

CREATE INDEX idx_translations_lookup ON translations(entity_type, entity_id, lang);

-- Core tables (no more name_xx columns)
CREATE TABLE categories (
    id INTEGER PRIMARY KEY,
    sort_order INTEGER NOT NULL DEFAULT 0,
    color TEXT, -- hex color for UI grid
    active INTEGER NOT NULL DEFAULT 1
);
-- translations: ('category', id, 'name', 'zh', '寿司'), ('category', id, 'name', 'fr', 'Sushi')

CREATE TABLE menu_items (
    id INTEGER PRIMARY KEY,
    category_id INTEGER NOT NULL REFERENCES categories(id),
    price_cents INTEGER NOT NULL, -- price in eurocents, no floats!
    vat_code TEXT NOT NULL CHECK(vat_code IN ('A','B','C','D','X')),
    kitchen_printer INTEGER NOT NULL DEFAULT 1, -- send to kitchen
    sort_order INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 1
);
-- translations: ('menu_item', id, 'name', 'fr', 'Saumon roll x8')

CREATE TABLE modifier_groups (
    id INTEGER PRIMARY KEY,
    min_select INTEGER NOT NULL DEFAULT 0,
    max_select INTEGER NOT NULL DEFAULT 1,
    menu_item_id INTEGER NOT NULL REFERENCES menu_items(id)
);
-- translations: ('modifier_group', id, 'name', 'fr', 'Sauce')

CREATE TABLE modifiers (
    id INTEGER PRIMARY KEY,
    group_id INTEGER NOT NULL REFERENCES modifier_groups(id),
    price_cents INTEGER NOT NULL DEFAULT 0,
    sort_order INTEGER NOT NULL DEFAULT 0
);
-- translations: ('modifier', id, 'name', 'fr', 'Sauce soja')

-- Order management
CREATE TABLE orders (
    id INTEGER PRIMARY KEY,
    table_number INTEGER,
    order_type TEXT NOT NULL CHECK(order_type IN ('dine_in','takeaway')),
    status TEXT NOT NULL CHECK(status IN ('open','closed','voided')) DEFAULT 'open',
    user_insz TEXT NOT NULL, -- operator INSZ
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    closed_at TEXT,
    subtotal_cents INTEGER NOT NULL DEFAULT 0,
    total_cents INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE order_lines (
    id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    menu_item_id INTEGER NOT NULL REFERENCES menu_items(id),
    quantity INTEGER NOT NULL DEFAULT 1,
    unit_price_cents INTEGER NOT NULL,
    vat_code TEXT NOT NULL,
    name TEXT NOT NULL, -- denormalized for fiscal archive
    modifiers_json TEXT, -- JSON array of applied modifiers
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- Fiscal archive (APPEND-ONLY, NEVER DELETE)
CREATE TABLE fiscal_events (
    id INTEGER PRIMARY KEY,
    event_type TEXT NOT NULL CHECK(event_type IN ('N','P','T','C','I','F','S','R')),
    sequence_number INTEGER NOT NULL UNIQUE, -- strictly sequential
    order_id INTEGER REFERENCES orders(id),
    pos_id TEXT NOT NULL,
    terminal_id TEXT NOT NULL,
    user_insz TEXT NOT NULL,
    event_data_json TEXT NOT NULL, -- full event payload sent to FDM
    fdm_response_json TEXT, -- full FDM response (signature, counters, etc.)
    fdm_id TEXT,
    fdm_datetime TEXT,
    event_label TEXT,
    short_signature TEXT,
    qr_data TEXT, -- 38-char URL for QR code
    created_at TEXT NOT NULL DEFAULT (datetime('now')),
    archived INTEGER NOT NULL DEFAULT 0
);

-- Payment tracking
CREATE TABLE payments (
    id INTEGER PRIMARY KEY,
    order_id INTEGER NOT NULL REFERENCES orders(id),
    method TEXT NOT NULL CHECK(method IN ('cash','card','other')),
    amount_cents INTEGER NOT NULL,
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);

-- User sessions
CREATE TABLE users (
    insz TEXT PRIMARY KEY, -- 11-digit INSZ number
    name TEXT NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('admin','cashier','waiter')),
    pin_hash TEXT, -- optional PIN for quick switch
    active INTEGER NOT NULL DEFAULT 1
);

-- Z-report archive
CREATE TABLE z_reports (
    id INTEGER PRIMARY KEY,
    report_date TEXT NOT NULL,
    sequence_number INTEGER NOT NULL,
    data_json TEXT NOT NULL, -- full Z-report data
    fiscal_event_id INTEGER REFERENCES fiscal_events(id),
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
```

---

## MVP Scope - What to Build First

The MVP is the minimum to run a single dine-in service at Tokyo Sushi Bar with fiscal compliance.

### Phase 1: Foundation (build this first)
1. **Cargo workspace** with the core crates, the `pos-engine` engine and the Tauri shell
2. **SQLite schema** - create tables, migration runner
3. **pos-core** - `MenuItem`, `Order`, `OrderLine`, `VatCode` types
4. **pos-db** - CRUD for menu items and orders
5. **Engine commands + Tauri wrappers** - `pos-engine` commands, wired up through `src-tauri/src/ipc` for menu queries and order management
6. **UI: Login screen** - INSZ input (numeric keypad, touch-friendly)
7. **UI: Menu grid** - category tabs + item grid + order cart sidebar
8. **UI: Order builder** - add items, adjust quantities, show running total with VAT

### Phase 2: Fiscal Core
1. **pos-fiscal** - `FiscalEvent` types, sequential counter, JSON archival
2. **pos-fiscal** - GraphQL client stub (mock FDM for dev - use zwartedoos.be virtual FDM later)
3. **pos-fiscal** - ticket data structure with all required fields
4. **pos-fiscal** - QR code generation
5. **UI: Checkout flow** - payment method selection → FDM call → receipt preview
6. **Sequence number management** - persist in SQLite, crash-safe

### Phase 3: Printing
1. **pos-print** - ESC/POS command builder (text formatting, cut, QR code raster)
2. **pos-print** - Receipt layout matching fiscal requirements
3. **pos-print** - Cash drawer kick command
4. **pos-print** - TCP transport (for Epson TM-m30III network printer)
5. Wire printing into checkout flow

### Phase 4: Reports & Polish
1. **X-report** (mid-day summary, non-resetting)
2. **Z-report** (end-of-day, resets counters, generates R-type fiscal event)
3. **Training mode** (T-type events, visual distinction)
4. **Pro forma / table management** (P-type events for open tabs)
5. **Copy ticket** (C-type event)

---

## Coding Standards

### Rust
- Follow the Google Go Style Guide philosophy adapted for Rust: clarity over cleverness
- Use `thiserror` for error types, `anyhow` only in the command layer (`pos-engine` commands and the `src-tauri` wrappers)
- All monetary values in **eurocents as i64** - NEVER use floats for money
- All timestamps as `chrono::DateTime<Utc>` in Rust, stored as ISO 8601 strings in SQLite
- Use `#[cfg(test)]` modules with unit tests for every crate
- Fiscal-related code MUST have comprehensive tests - this is legally mandated behavior

### Vue 3 / TypeScript
- Strict mode, no `any`
- **Composition API only** - `<script setup lang="ts">` in every SFC, never Options API
- **Pinia** for all shared state - components never hold business state locally
- All Tauri IPC calls go through typed wrappers in `api/ipc.ts` - components call stores, stores call ipc
- Scoped styles in SFCs (`<style scoped>`) + CSS custom properties from `tokens.css`
- No UI framework (no Vuetify, no PrimeVue, no Nuxt UI) - custom components only, optimized for touch POS
- Props: use `defineProps<{}>()` with TS interfaces, not runtime validation
- Emits: use `defineEmits<{}>()` typed
- Composables (`use*.ts`) for reusable logic shared across views

### General
- All user-facing text must support Chinese simplified (ZH, primary for staff) and French (FR, for fiscal compliance and clients). Dutch/English are bonus.
- Comments in English
- Commit messages: conventional commits (feat/fix/refactor/docs)

---

## Hardware Context

### POS Terminal
- **Penetek A3216 M82** or **Advantech USC-360J**
- Intel Celeron J6412, 8GB RAM, 128GB SSD
- 15.6" FHD 1920x1080 PCAP touchscreen
- IP65 front panel
- Fanless, x86_64, Linux compatible
- USB ports, RJ45 LAN, COM ports, RJ11 cash drawer

### FDM (Fiscal Data Module)
- **module2** (PRACSYS, SCE 2.0 certified), chosen 2026-09-27
- Connects to POS via LAN: GraphQL over HTTP (port 80), or HTTPS (443, recommended) with module2's mTLS client certificate (`fdm_ca_file`, `fdm_client_cert_file`, `fdm_client_key_file`; module2's certificates are X.509 v1, checked by `pos-fiscal::fdm_tls`, not webpki)
- Every FDM requires its bearer token (`fdm_token_file`, or entered by a manager in the Android settings: `commands/fdm_token.rs`, file `fdm-token` of the data directory, never in the database, a backup or a log; each change is a row of `owner_settings_log`; a bundle with another token wins over it); the POS's posId must be allowed in the FDM settings
- Connects to SPF Finances cloud itself
- Development and certification test machine: module2 online simulator `http://fdm.module2.be/graphql/` (posId `CPOS0031234567`), no physical FDM at the intake (manual §IV: "fournissez un simulateur avec la machine test")
- Other certified FDMs are protocol-compatible, untested

### Printer
- **Epson TM-m30III** - 80mm thermal, connected over LAN (the POS does not print over USB). The way in is found per printer, encrypted first (`pos-print/src/lane.rs`): raw over TLS on 9143, else ePOS-Print over HTTPS on 443 (`epos.rs`), else raw TCP on 9100. Epson printers sold in the EU since August 2025 have "Secure Printing" on and never print a job sent to 9100. Not tried on a real printer yet (decisions EP-D1 to D6 in `docs/android/DECISIONS.md`)
- ESC/POS protocol
- RJ11 port for cash drawer

### Cash Drawer
- Standard RJ11 connected to printer
- Opened via ESC/POS command: `0x1B 0x70 0x00 0x19 0xFA` (5 bytes)

---

## What This POS Does NOT Do (Out of Scope for MVP)

- **Own webshop frontend** - separate project (tsb-customer, Nuxt 3 SSR); its orders reach the POS only through pili-api (see below)
- **Payment terminal integration** - cash + manual card entry for MVP (a linked card terminal is an optional installation setting, see "Payment terminal (EFT)")
- **Multi-terminal sync** - single terminal for MVP
- **Inventory management** - not in MVP
- **Customer loyalty** - not in MVP
- **Kitchen Display System (KDS)** - kitchen printer only for MVP

### Online orders through pili-api (in the certified binary, switched per installation)
- The POS never talks to HubRise or a delivery platform (decided 2026-12-12): pili-api, the Go backend, does. The POS pulls the external orders from pili-api, signs each one like a till sale, sends the status changes back and syncs its menu both ways (below). Contract v1.1: `docs/internal/design/EXTERNAL_ORDERS_API.md` (`GET /orders`, `PATCH /orders/{id}`, `GET` and `PUT /catalog`, `PUT /inventory`, `POST` and `GET /catalog/changes`). Client: `crates/pos-pili-api` (poller every 10 s, outbox of the status changes, the sold-out products and the menu changes, catalog export, `pili_api_sync` state). `crates/pos-hubrise` is now local only (no network): an order resolved against the menu (`webshop.rs`), the local queues (`outbox.rs`, `inventory.rs`) and the switch. The crate and command names keep "hubrise" for history.
- Set up by the `pili_api` section of `pos.json` (`url`, `token_file`: the bearer token lives in a file, never in the database, a log or `pos.json`); without it nothing is pulled (`hubrise_not_configured`). Errors: `hubrise_not_connected` (token refused), `hubrise_unreachable` (with the detail), `hubrise_refused` (another 4xx).
- One binary for every installation (decided 2026-10-03): the `cert` feature includes `hubrise`; invoicing and Peppol are in every build (V11-D1, no `peppol` feature; they are part of the v1.0.0 certification). Whether online orders run is the installation's switch: `online_orders_enabled` in `pos.json` (older name `hubrise_enabled`, default off), then an admin in Settings; every change in the append-only `integration_switch_log` (migration 25, `commands/integrations.rs`). Off: no pull, no status or sold-out push, accept/reject/pull refused (`hubrise_disabled`); settling an already signed order (handover, refund, closing) always works. The menu is not governed by the switch: the catalog export and the change sync run whenever the `pili_api` section is configured (sold-out goes with the whole catalog only while the switch is on). Switching off is refused while online orders are unsettled. The UI reads the switch at runtime (`stores/integrations.ts`), no build-time flag.
- An order whose products the menu does not have waits for review (`needs_review`); a menu save or a manual pull ("Actualiser les commandes") resolves the waiting orders again. A reject sends a reason code (`out_of_stock`, `too_busy`, `closed`, or none).
- B2B invoices (event I, M150): `commands/invoice.rs` reads the lines and VAT from the archived signed sales (the UI sends sale ids and a customer id), numbers the invoice `<year><seq>` (one continuous sequence), signs I with `costCenter` CUSTOMER and the `fdmRefs` of the sales, and writes `invoices`, `invoice_sales` and `peppol_deliveries` in the archive transaction (`PendingContext::Invoice`). Peppol delivery (`commands/peppol_queue.rs`, `crates/pos-peppol`) runs only with a `peppol` section in `pos.json` and only for Belgian customers; without that section an invoice to a `BE` VAT number is refused before signing (`invoice_peppol_required`, V11-D55), and once configured a delivery failure never blocks the invoice; the Storecove shape is tested against `pos-fdm-mock` only. Decisions V11-D1 to D55 in `docs/android/DECISIONS.md`.
- Every online order (Deliveroo, Uber Eats, own webshop) must end in an N event signed by the FDM (SPF FAQ Q203). Prepaid: N at acceptance (APP for platforms, ONLINE for the webshop). Unpaid: P at acceptance, N at handover. Rejected orders are never signed; a cancellation after N is a manager-confirmed refund N. The restaurant cancels an accepted order itself (`webshop_cancel_order`, manager and PIN) only where pili-api says `can_cancel` (webshop, Uber Eats): see "Online orders board".
- The menu is edited at the till (works offline) and in pili-api's dashboard (contract v1.1, `EXTERNAL_ORDERS_API.md` section 5; owner decision 2026-12-12). Every editor save and allergen change is journalled per field in the edit's transaction (`crates/pos-pili-api/src/changes.rs`, migration 95) and pushed by the outbox worker (`catalog_sync.rs`, `POST /catalog/changes`), after a baseline: `GET /catalog` first; pili-api has none, the whole menu goes with `PUT /catalog` and an `export_id` (the exports sent before the baseline is done are kept with the SHA-256 of their bytes, migrations 98 and 99, so a lost answer is recognised by `baseline_export_id`, `export_id` or `catalog_sha256`); pili-api has one, the POS merges it first (`pending_pull`, `catalog_pull::apply_snapshot`); a key pili-api does not know goes as a `_create`, parents first; a feed `reset` merges `GET /catalog` again. The gift voucher system rows (`pili:%`) are never journalled, pushed or written from outside; sold-out stays on `PUT /inventory`. The same pass pulls and applies the dashboard's changes (`catalog_pull.rs`, `GET /catalog/changes`, last write wins per field against `catalog_field_clock`, a tie to the dashboard; the loser is journalled `superseded`). The local write is `commands/menu_remote.rs` (`MenuApplier`): the editor's validation (names, prices 0 to 9 999,99 EUR, VAT letters A/B/C/D/X, codes, a group or option never moved) and queries, one `menu_change_log` row per write with `changed_by` `pili-api:<author>`, allergens through `allergen_change_log`; it runs no POS access check (a remote change is authorised by the restaurant's dashboard account at pili-api, its author is pili-api's free text); a refused change is journalled `invalid` with its reason, a child whose parent is not here yet is held. Order lines keep their snapshot, so no open order, archived event or signed ticket changes (AM art. 44). A pass that wrote something resolves the online orders waiting for review again (`re_resolve_pending`, as after a till save) and emits `menu-changed` (`EngineEvent::MenuChanged`); the open editor keeps its form and shows a notice (`menu_ed_remote_notice`, reload button). Settings panel "Synchronisation du menu" (`CatalogSyncPanel.vue`, `stores/catalogSync.ts`, managers, shown whenever `pili_api` is configured, online orders on or off; the Compose panel and editor notice are still to do, `docs/android/phases/CATALOG_SYNC_KOTLIN.md`): `catalog_sync_status` (managers, read only: baseline, pending, last sync, error, the last 20 refused or superseded changes, `pos-pili-api/src/catalog_status.rs`; the panel shows a loading row, then the status or its error with a retry, and reads it again every 30 s) and `sync_catalog_now` (managers: one pass now, the backoff ended under the PUT lock, push then pull; `commands/menu_sync.rs`). A failure of the menu sync carries its own code (migration 97 keeps its kind): `hubrise_unreachable` (the network only), `catalog_sync_refused` (a 4xx), `catalog_sync_held` (429, 413, nothing settled), `catalog_sync_failed` (anything else). A save of the editor carries the entry as the form loaded it (`base`, both UIs); a save without a base (an older client), once the first sync is done, is refused (`menu_changed_meanwhile`) on a field it changes whose last change is a dashboard edit received less than 10 minutes ago (`menu_admin.rs::guard_without_base`). `export_catalog` stays in the engine for older clients: the same pass as `sync_catalog_now`, the baseline included (`GET /catalog` first, the whole menu `PUT /catalog` only when pili-api has none, `crates/pos-pili-api/src/catalog.rs`), so a whole PUT never lands on an existing catalog; rows keep their `external_id`, a row made on the POS gets a stable key (`pos-i<id>`, ...) at its first save or export; the result is kept in `pili_api_sync` for the status panel. A group stays on its product and an option in its group (`menu_parent_fixed`). pili-api step 6b (`EXTERNAL_ORDERS_API.md` sections 3 to 5): a change answered `held` (`manual_link`) stays pending, set aside with the changes of its children, until its key shows up in the feed or leaves the `pending_keys` list of `GET /catalog` (`pos-pili-api/src/holds.rs`; the panel shows `waiting_link` and `waiting_keys`); the later changes and the children's `_create`s of an entity whose `_create` is held wait with it, and a change goes in a later batch than the `_create` of an entity it needs, so none comes back `invalid` for an unknown parent; the list is read once when it never was (a first sync made before migration 100); the baseline `PUT` sends `exported_at` = the menu read and `"publish": false` (every `PUT` does); a superseded `_create` is judged per field (`current.clocks`); the merge after a feed reset pushes back every newer local field, a dashboard value as `restore:dashboard`, a `d-` entity as a `_create`; `sync_catalog_now` (and `export_catalog`) then asks `POST /catalog/publish` with a new `request_id` per press (`catalog_publish.rs`; only a press whose `POST` got no answer is sent again with its id, within 24 h), only when the pass did not send the whole menu as the first sync, the first sync is done at its end (a pass that completed the merge of pili-api's existing catalog does publish) and the pass went through entirely (`publish_skipped` says why not), the worker only reads its state again (a failed read keeps the answered state), and `catalog_sync_status` carries the last request (`publish`); while online orders are on, each pass reads `GET /inventory` and applies the dashboard's sold-outs through `sold_out_log` (author `pili-api:dashboard`, never pushed back, an `until` already past in pili-api's time skipped; `inventory.rs`) and emits `menu-changed` with `applied` 0 and `soldOut` the count (the grid refreshes, no editor notice, no new resolution of the online orders).
- Migrations: 80 sale by weight (`schema_weight.rs`), 1 to 9 base, 10 pending_signs (signing recovery), 11 table plan (`table_plan`, `table_plan_log` append-only; `commands/table_plan.rs`), 12 to 19 reserved for certified hotfixes, 20+ HubRise (`schema_hubrise.rs`, 25 the integration switch), 21 catalog sync (`schema_catalog.rs`, feature `catalog-sync`), 27 payment terminal (`schema_eft.rs`, not feature-gated: `eft_payments`, never deleted, a final answer never changes), 23 price changes (`order_price_changes`: an online order's discounts, spread over its product lines and sent as priceChanges of scope EVENT; `pos-fiscal/src/price_change.rs`), 28 presence registration (`users.presence_only`, `staff_shifts.started_by` / `ended_by`; not feature-gated: a manager clocks a presence-only employee in and out with `commands::social::do_clock_in_employee` / `do_clock_out_employee`), 30 till discounts (`schema_till.rs`, not feature-gated: `order_entries.till_op`, append-only `till_discounts`; `commands/discount.rs`: a manager's PIN-confirmed order discount, offered item or offered line, written as priceChange TILL-DISCOUNT / TILL-FREE / TILL-FREE-LINE; a line with one unsent entry gets the change directly, else a PRICE_CHANGE correction pair; on a registered dine-in table a P ORDER is signed at once), 31 kitchen notes (`schema_till.rs`, not feature-gated: `order_lines.kitchen_note` and `kitchen_note_printed`, local data only; `commands/order.rs::do_set_line_note`: a staff member's note of at most 60 CP858-printable characters per cart line, printed under its item on the bar / kitchen slip, a MODIFICATION note slip when the line already went to the kitchen; never part of any FDM message, product name, ticket or export), 40 to 42 the invoicing / sold-out / menu editor group (`schema_invoicing.rs`, not feature-gated): 40 invoicing (`b2b_customers`, `invoices`, `invoice_sales`, the extra `peppol_deliveries` columns, append-only `peppol_delivery_log`, view `v_invoice_journal`), 41 sold-out (`menu_item_sold_out`, append-only `sold_out_log`, `hubrise_inventory_sync`), 42 menu editor (append-only `menu_change_log`), 60 to 63 the owner features (`schema_owner.rs`, not feature-gated): 60 owner settings and alerts (`owner_settings`, append-only `owner_settings_log` and `owner_alert_log`), 61 allergens, 62 courses, 63 gift vouchers (see the sections below), 70 staff badges (`schema_badges.rs`, not feature-gated: `badge_settings`, `staff_badges` revoke-only, `badge_log` and `badge_scans` append-only; see "Staff badges"), 90 numbered takeaway (`schema_takeaway.rs`, not feature-gated: `takeaway_tags`, local data only; see "Numbered takeaway"), 91 table zones and covers (`schema_zones.rs`: `zone_names` columns on `table_plan` and `table_plan_log`, `order_covers`; see "Table plan"), 92 favourites cache (`schema_favourites.rs`: `favourites_top_sold`, `favourites_cache_meta`; see "Favourites tab"), 93 manager PIN reuse (`schema_till.rs`: `till_discounts.pin_reused`; see "Manager PIN kept per order"), 94 pili-api (`schema_hubrise.rs`: `pili_api_sync`, `pili_api_failed_orders`; empties `hubrise_connection`, so no old HubRise token stays, releases the catalog sync state and sets aside what was queued for HubRise), 95 to 100 the menu sync (`schema_menu_sync.rs`, not feature-gated): 95 catalog changes (append-only `catalog_changes` and its push state `catalog_change_state`, `catalog_field_clock`, `catalog_known_keys`, `catalog_sync_cursor`; local data, never fiscal), 96 catalog pull (`catalog_sync_cursor.last_pull_at`, `pull_error`), 97 catalog error codes (`catalog_sync_cursor.last_error_code`, `pull_error_code`), 98 catalog export id (`catalog_sync_cursor.sent_export_id`, `sent_sha256`), 99 sent exports (`catalog_sent_exports`: every `PUT /catalog` sent before the baseline is done, emptied once it is; `catalog_sync_cursor.reset_epoch`, the feed resets; `catalog_change_state.retry_at`, no longer used since step 6b), 100 catalog holds and publish (`catalog_pending_keys`: the keys waiting for a manual link in the dashboard; `catalog_change_state.held_reason`, `held_entity`, `held_key`; `catalog_sync_cursor.pending_keys_at`, `restoring`; `catalog_publish_requests`, never deleted (rows are updated as a request moves)), 101 to 104 the database review (`schema_integrity.rs`, not feature-gated but 102): 101 hot path indexes, 102 price change line index (HubRise builds), 103 partial indexes `WHERE json_valid(...)` on the JSON look-ups of `fiscal_events` (a query must carry the same `json_valid` term to use them) and the nullable `fiscal_events.fdm_raw_response` (not written yet: the raw body does not reach the archive), 104 integrity triggers (an entry sent once, a closed order never reopens and its lines' fiscal content is frozen, `payments` append-only, counters only go up, a Z number used once, a gift voucher balance never below zero), 105 sign request closures (`schema_signing.rs`: `pending_signs.refusals`, `refusal_codes`, `pending_sign_closures`), 106 late sign answers (`schema_signing.rs`: `late_sign_answers`, the events a resend archived while their operator was told to try again; claimed once; see 110), 107 manual card payment resolutions (`schema_eft.rs`: `eft_manual_resolutions`), 108 pay on collection (`schema_takeaway.rs`: `takeaway_tags.pay_on_collection`, `pickup_time`; see "Takeaway paid on collection"), 109 split bills (`schema_split.rs`; see "Split bill, one ticket per person"), 110 unshown sign answers (`schema_signing.rs`: `late_sign_answers.followed_up_at`, so an operation whose till died before its result was shown is not signed twice, LA-D6), 111 request of event (`schema_signing.rs`: the index on `pending_signs.fiscal_event_id`, to find the stored ticket a copy prints, RV-D1), 112 shift departures (`schema_shifts.rs`: append-only `shift_departures`, the hour somebody says they left at; see "Forgotten end of shift"), 113 online order cancel and slip (`schema_hubrise.rs`, HubRise builds: `webshop_orders.cancelled_by`, `cancel_reason`, `kitchen_slip`; see "Online orders board"). The SHA-256 of every migration's SQL is pinned in `crates/pos-db/src/migrations.sha256`: a new migration adds its line, a line never changes. Migration 11 table plan is described under "Table plan".
- Tests run against the pili-api mock (`crates/pos-pili-api-mock`, axum, in-process through `pos-engine-testkit`'s `pili_api.rs`) in `crates/pos-engine/tests/hubrise_*.rs` and `pili_api_*.rs`; `pos-hubrise-mock` only provides the order builders and the seed catalog (`catalog_map.rs`). The same mock, as the `pos-pili-api-mock` binary (`--listen`, `--token-file`, `seed-menu <pos.db>`), serves the real-binary end to end `scripts/e2e_online_orders.sh` (`ui/e2e/real-binary/online_orders.test.mjs`: pull, accept N, P then N at handover, reject with a reason, catalog export, sold out).

### Online orders board (in the certified binary)
- The engine decides what staff may do with an online order, the screens only show it (`WebshopOrderSummary`, `commands/hubrise.rs`; rules by source in `commands/online_times.rs`): `answer_by` (Deliveroo 3 min, Takeaway 5, Uber Eats 10), `accept_choices` (the times beside "Accepter"), `delay_choices` ("Retarder": webshop 15/30/45, Deliveroo 4/6/10 and never more than 10 min in all, nobody else), `can_cancel`, `customer_phone` with `phone_access_code` (a platform's number is its support, the code is for calling it), `extras`, `cash_tendered_cents` and `cash_change_cents` (apart from the note), `kitchen_slip_missing`.
- `webshop_cancel_order` (a logged-in manager and their PIN, never in training): one transaction marks the order, stores who and why and queues `cancelled` for pili-api, then the refund N (prepaid) or the closing of the P is signed. FDM down: the order stays cancelled and its refund waits on the board. A feed older than the cancellation never undoes it. Refused elsewhere with `webshop_cancel_not_possible`.
- `webshop_orders.kitchen_slip` (`due`, `missing`, or NULL): set at the acceptance, cleared when the slip is out, dismissed or not wanted; `due` at start becomes `missing` (`print.rs::set_kitchen_slip`). Tests: `hubrise_cancellations.rs`, `hubrise_order_card.rs`.

### Table plan (in the certified binary)
- Table plan (decided 2026-10-10): which table numbers the Tables screen shows, as numbers and ranges ("1-12, 20-25", 1 to 999, at most 200). `pos.json` gives the starting value (`tables`, else 1 to `table_count`); a manager changes it in Settings, panel "Plan de salle" (`get_table_plan` anyone, `set_table_plan(plan, zone_names)` managers, error `table_plan_invalid`). Same switch semantics as HubRise: first start or a NEW `pos.json` plan sets it, otherwise the last value stays; every change in the append-only `table_plan_log`. A table out of the plan with an open order stays visible. No fiscal data depends on it (`crates/pos-core/src/table_plan.rs`).
- Zones (UX audit T1, migration 91): one or two letters before a range name a zone, "A 1-20, B 21-40"; a letter also covers the following ranges that have none, up to the next letter, and ranges before the first letter have no zone. A number belongs to one zone only (numbers stay unique across the plan, as A-19 and B-30 are distinct tables in Xudox). `parse_zoned` returns `PlanTable { number, zone }`, `format_zoned` writes the canonical form (zone-less ranges first, then each zone alphabetically), `label` writes "A-19". Optional zone names ("A · Salle, B · Terrasse", 20 characters each) are stored with the plan (`zone_names`, logged with it, a bad name reuses `table_plan_invalid`). `TableInfo` carries the zone. The label is display only (Tables cards under zone headers, header chip, table picker, toasts, reports, checkout recap, kitchen and bar slips, transfer slip); the table identifier of every signed request and of the fiscal ticket stays the number (`tests/table_zones.rs` checks the archived requests). A plan without letters behaves as before ("19").
- Server and covers (T5): `TableInfo` also carries the initial of the user who opened the order (the round badge on an occupied card) and the covers. `get_order_covers` and `set_order_covers` (`commands/covers.rs`, table `order_covers`, 1 to 30, none clears them, error `covers_invalid`): local data, never signed (tested), shown as "4 couv." on the card, and only a HINT at checkout (the matching equal-parts button is marked and "Autre" starts on that number; the sale is never split by itself).
- Long press on an occupied table card (T7, 500 ms): a sheet "Ouvrir / Addition / Déplacer / Payer" in both UIs (Vue pointer events with a timer in `utils/longPress.ts`, Compose `combinedClickable` under a 500 ms `LocalViewConfiguration`; no context menu). No new engine command: "Addition" is `sign_pre_bill` of that order without opening it, "Payer" loads the order and opens the checkout, and the two are for the roles that take payments.

### Copies and papers that did not print (in the certified binary)
- A copy (event C) prints what its original printed: `commands/copy.rs::original_ticket` reads the ticket, invoice or report stored with the signed request (`pending_signs.context_json`) and the FDM's answer, never today's order, shop, user or version. X, Z and user reports are copied too (Z history: at once on paper, one button per paper); an event with nothing to print is refused before signing (`copy_nothing_to_print`).
- `PaperOutcome { printed, printer_warning }` on `ReportResult` and `CopyResult`, `printer_warning` on `InvoiceResult`: both UIs say when a signed paper did not come out. The event is never signed again for it.
- A cash amount under 5 cents is not rounded. Decisions RV-D1 to D10 in `docs/android/DECISIONS.md`; tests `copies_as_printed.rs`, `printed_equals_signed.rs`, `restart.rs` (a till killed while the FDM holds its answer), `upgrade.rs`, `update_while_waiting.rs`.

### Payment correction (in the certified binary)
- Payment correction (M132, 2026-10-17): a manager (PIN) corrects the method of one MANUAL payment line of a sale of the current booking period: event F `signPaymentCorrection` (line removed in negative, same amount under the new method, `fdmRef` of the sale), one per sale, no ticket, no drawer. Refused: refund, unpaid, online, refunded, training mismatch, closed period, terminal card, same method, rounding. Commands `list_sale_payments` and `correct_payment` (`crates/pos-engine/src/commands/payment_correction.rs`); the reports count it in `negativeCorrections` / `positiveCorrections` (`report_totals.rs`), the user report credits the signing manager. Gift vouchers (INT-D19): a `VOUCHER_STORE` line is never corrected (`payment_correction_gift_voucher`, the voucher movement is written in the sale's archive transaction), a correction never targets the gift voucher method (`payment_correction_method`), and a line of a voucher-selling sale never moves to meal vouchers (`gift_voucher_payment_invalid`, same rule as the checkout); both UIs show the voucher line locked with a note.

### Table transfer (in the certified binary)
- Table transfer (M122, 2026-10-17): `transfer_table` (`crates/pos-engine/src/commands/table_transfer.rs`) moves the open dine-in order of a table to another table: unregistered lines are sent as an order first, then event P `signCostCenterChange` carries one `costCenter` reference (`O<order id>`) on both sides with the two table ids (FAQ Q212). The order keeps its id, lines and approved terminal payment. Refused: a target table holding an order with lines (`TABLE_TRANSFER_TARGET_BUSY`, no merge in v1), an order with no lines, a pending signature on the order. An empty order left on the target is voided with the move. A late FDM answer applies the move when archived, unless the target meanwhile got an order with lines: then the order stays on its source table and the retry returns `TABLE_TRANSFER_NOT_MOVED` (V1F-D60). A "TRANSFERT DE TABLE" slip (date, operator, table to table, no amount) is printed. The UIs move at once on a tap on a free table (header chip, cart "Plus" menu, Tables "Déplacer" mode, table action sheet) with no confirmation dialog, and a toast "Table 4 déplacée en 9" keeps an "Annuler" button for 5 s that moves the order back with a second, ordinary transfer (UX audit C8). Tests: `m122_cost_center_change` (`spf_e2e_fixtures.rs`), `tests/table_transfer.rs`.
### Owner alerts (in the certified binary, off by default)
- Telegram messages to the owner's phone (decisions V12-D11 to D16): the FDM stops answering, a printer, the card terminal or the scale is down, the day's Z is missing at its deadline, an online order waits. Engine module `crates/pos-engine/src/alerts/` (`rules.rs` pure dedupe and rate-limit state machine, `telegram.rs` channel, `text.rs` fr/zh/en messages, `mod.rs` worker loop started by `start_background`), commands `get_owner_alerts`, `set_owner_alerts`, `send_test_alert`, `list_owner_alert_log` (`commands/alerts.rs`, managers only; errors `alerts_invalid`, `alerts_token_missing`, `alerts_send_failed`). Settings live in `owner_settings` (migration 60, `owner_settings_log` and `owner_alert_log` append-only); an absent key is off. The bot token is a file (`alerts.telegram_bot_token_file` in `pos.json`), never in the database, a log or a screen. Messages carry no personal data, never block a sale or a Z, and are capped at 20 per hour. Panel "Alertes sur téléphone" on both UIs; dossier annex `docs/SUBMISSION_ARTIFACTS/ALERTES_PROPRIETAIRE_FR.md` (and `docs/android/dossier/ALERTES_PROPRIETAIRE_FR.md`).

### Allergens (in the certified binary, non-fiscal)
- The 14 EU allergens (decisions V12-D17 to D21; migration 61: `menu_item_allergens`, `modifier_allergens`, `allergen_declarations`, append-only `allergen_change_log`). `pos-core/src/allergen.rs` holds the enum, the Annex II numbers and the fr/nl/en/zh/de names. A product or option is declared when it has a row in `allergen_declarations`; an empty declared list means "no allergen", no declaration means "information not available" (never shown as "none"). Two levels: contains and may contain (traces). Engine `commands/allergens.rs`: `list_allergens` and `get_allergen_sheet` (any user), `print_allergen_sheet` (staff, slip `pos-print/src/allergen_sheet.rs`, no price, languages fr/nl/en/de, zh prints French), `set_allergens` (admin; wired into the menu editor on both UIs, INT-D20: the product and option forms cycle none / contains / may contain per allergen and the same "Enregistrer" writes the entry, then `set_allergens`). Order screen on both UIs: numbered badges on tiles and options, an "Allergènes" mode (tap opens the sheet), a legend. Allergens never reach a signed request (tested).

### Courses (removed in 1.0.3)
- "Service en plusieurs temps" was removed (D3-D1, `docs/android/DECISIONS.md`). Migration 62 and its tables (`order_line_courses`, `order_course_releases`, `kitchen_slip_entries`) stay and are neither read nor written.

### Numbered takeaway (in the certified binary, non-fiscal)
- Each takeaway sale gets a number of the day, "E-61" (UX audit T2): migration 90 `takeaway_tags(order_id, day, number, customer_name, customer_phone, created_at, contact_cleared_at)`, unique `(day, number)`; `commands/takeaway.rs`, `pos-db/src/queries/takeaway.rs`. The number is assigned when the takeaway is created (`do_create_order`, never for an online order, which keeps its platform reference): `max(day max, first - 1) + 1`, capped at 9999, restarting each business day (`business_date` with `day_end_hour`, the same "day" as the Z). An empty takeaway voided by `void_empty` drops its tag, so the number is reused. The first number is the setting `takeaway_numbering` (`{firstNumber}`, 1 to 999, default 61) in `owner_settings` (append-only log), read by staff (`get_takeaway_numbering`), set by a manager (`set_takeaway_numbering`, panel "Plan de salle" of Settings). `get_takeaway_tag` and `set_takeaway_customer` (staff, an open non-online takeaway only) read and put the optional customer name (30 CP858 characters) and phone (3 to 15 digits, shown in groups); errors `takeaway_number_invalid`, `takeaway_name_invalid`, `takeaway_phone_invalid`, `takeaway_customer_not_takeaway`. The name and the phone are personal data: the mail-outbox background tick clears them 72 hours after the tag was made (`purge_contacts`, like the ticket delivery recipients); the number stays. The number and the name show on the Tables takeaway cards (`TakeawayInfo.number`, `label`, `customer_name`), in the order header ("À emporter E-61 · Dupont", with an "Ajouter un nom" button: text keypad for the name, then the numeric pad for the phone) and in large type on the kitchen and bar slips (`pos-print/bar_ticket.rs::TakeawayMark`, under "Vente directe"); the phone is never printed, and the pre-bill and the sale ticket are untouched. Nothing of it enters an FDM request, a product name, a signed ticket or an export (tested: `tests/takeaway_numbers.rs` plants a name and a phone and checks every archived text, and `pos-export` keeps them out of the stats).

### Takeaway paid on collection (off by default)
- "À emporter, payer au retrait" (never "commande par téléphone"): the kitchen gets the takeaway at once, the customer pays when collecting it. Switch `takeaway_pay_on_collection` in `pos.json` only (default false, no screen): it stays off until the SPF has answered the owner's question. `set_takeaway_pickup(order_id, pay_on_collection, pickup_time)` marks an open takeaway (errors `takeaway_pickup_disabled`, `takeaway_pickup_time_invalid`, `takeaway_pickup_registered` once a P is signed). The order then behaves like a table: P `signOrder` when it goes to the kitchen, later P for changes, one N at the payment, all with the cost center `{id: "E-61", type: OTHER, reference: "O<order id>"}` (`pos-fiscal::event::build_pickup_cost_center`; POS description v2.2 §1.3, interrupted sale). Cancelled after its P: every line is corrected, then an N of 0,00 EUR carries the journal, like a cancelled online order. The slip prints "A emporter" and "Retrait 19:00". Tests: `tests/takeaway_pickup.rs`.

### Bar and kitchen printers, slips in Chinese (non-fiscal)
- `commands/slip_printers.rs`, owner setting `slip_printers` (append-only `owner_settings_log`, no migration): up to 8 printers (name, address, 80 or 58 mm, slip language), a category goes to one printer, a product may name another one, what names none goes to the first. A round is cut into one slip per printer. An empty list keeps the single slip printer of `pos.json`, as before. A slip that did not come out stays in memory (50 at most) and can be printed again or dismissed. Slip language per printer: `ticket`, `chinese`, `both` (Chinese in large type, the ticket name under it); Chinese goes as UTF-8 with the printer's own font, all the rest stays CP858 (not tried on a real printer yet). Nothing of it reaches a signed request, a ticket or a report (`tests/slip_printers.rs`).

### Quick notes (in the certified binary, non-fiscal)
- The chips of the kitchen note dialog (UX audit C11): `commands/quick_notes.rs`, `get_quick_notes` (staff) and `set_quick_notes` (manager), stored in `owner_settings` under `quick_notes` (append-only `owner_settings_log`, no migration). Default list of nine French notes; at most 24, each one through the kitchen note rules (`clean_note`: 60 CP858 characters), blanks dropped, repeats (ignoring case) dropped, error `quick_notes_too_many`. A tap appends the chip to the note, comma separated; the note keeps its own validation. The list never reaches a signed request or the archive (tested). Panel "Notes rapides" in Settings on both UIs.

### Service settings and cash position (in the certified binary, non-fiscal)
- `commands/service_settings.rs`, `get_service_settings` (staff) and `set_service_settings` (manager), owner setting `service` (append-only log, no migration): `returnToTables` (default on: the order screen goes back to the tables after "Envoyer en cuisine") and `tableWaitMinutes` (default 30, 0 = never, else 5 to 180, error `service_settings_invalid`: a table that waits longer is marked on the plan). Screens on Android only.
- `commands/cash_position.rs`, `get_cash_position` (manager, read only, signs nothing): the last signed drawer count (M133) and what moved cash since, across a Z (a Z does not empty the drawer): cash sales with their rounding, less refunds, payment corrections, cash in and out. `expectedCents` is null until a first count. Training and real events never mix (`tests/service_day.rs`).
- `commands/open_day.rs`, `get_open_day` (manager, read only, signs nothing): the open booking period before its Z (tickets, sales, cash, card, other, rounding, whether it holds an event and a drawer count), read from the turnover of the Z itself (`report_totals::turnover`), so `cash + card + other = sales + rounding`.
- `list_copyable_tickets` and `find_ticket_by_number` say how a ticket was paid (`paymentMethods`: `cash`, `card`, `other`).

### Favourites tab (in the certified binary, non-fiscal)
- The first tab of the order screen (UX audit C12), `commands/favourites.rs`: `get_favourites_settings` (staff), `set_favourites_settings` and `set_favourite` (manager), `list_favourites(lang)` (staff). The setting is in `owner_settings` under `favourites` (`{mode, selection}`, append-only `owner_settings_log`). Mode `top_sold` (default): the 18 best sellers of the last 30 booking days, read from the archived signed N events (the sales report's source: refunds count negative, training is left out), cached in `favourites_top_sold` and `favourites_cache_meta` (migration 92). The places are fixed (UX study 2026-12-22): recomputed on a new business day or after a Z only (hourly while the tab holds fewer than 18), a product still among the 18 keeps its place, a new one takes a freed one; a sold-out product stays, marked; an inactive one or one of a switched-off category gives its place to the next. Mode `selection`: the products a manager starred in the menu editor (a star per product), in the order of addition (a product whose category is switched off is not shown, as on the category tabs), at most 30 (errors `favourites_invalid`, `favourites_too_many`). The gift voucher system product is never a favourite. The tab is hidden when empty and opens by default when it has products; a product behaves there like in its category (code, sold-out mark, allergen mode). Nothing reaches a signed request, an archived event or an export: a sale signs the same lines with or without a favourites setting (`tests/favourites.rs`).

### Manager PIN kept per order (in the certified binary)
- One manager PIN per order for discounts (UX audit P8), `commands/pin_grant.rs`: after a manager confirmed a discount, an offered item or an offered line with their PIN, the next discounts, offers and removals on the SAME order by the SAME logged-in manager within 2 minutes (`EngineTimers.manager_pin_grant`, default 120 s, counted from the typed PIN and never extended by a reuse) do not ask for it. The grant is bound to (session user, order id, expiry), lives in memory only, and is dropped by every lock (manual or idle), logout, end of shift and login, by an order switch (`set_active_order` to another order or to none, `leave_order` for any reason but `send_to_kitchen`) and by the sale of the order. `apply_discount` and `remove_discount` take an optional `pin`: absent, the grant stands in, else `pin_required` and nothing is written; a removal uses the grant but never opens one, and a refused discount leaves none. The result carries `pinReused` and `pinGrantMs`, which the UIs keep only as a hint to try without a PIN first (a stale hint costs one `pin_required` and the pad). Every use is written in the append-only trail `till_discounts` with `pin_reused` (migration 93). "Client parti sans payer", the payment correction, refunds, the remote support and the settings never consult the grant (`access::confirmed_operator`), and the archived N is the same with a typed or a reused PIN (`tests/manager_pin_grant.rs`).

### Split payment and the cash line (in the certified binary)
- The split of a bill (UX audit P3) is one sale: one N ticket, several payment lines, no table split event (one ticket per person is the next section). The UIs offer equal parts (2 to 4, or "Autre" 2 to 20) and "Par plats" (the units of the cart lines checked for each part, discounts and offered lines shared pro rata, the remainder cents on the first units); the units never enter an FDM request. Several CASH parts are collected by the UI, each with its own given amount and change, and merged into the SINGLE cash payment line the engine accepts (POS description v2.2, 7.1: the cash payments "apparaissent comme une seule ligne de paiement sur le ticket, ARRONDIE", the total of the roundings at most 2 cents; the engine still refuses two cash lines). The cash due of a cash part is `round5(taken + part) - round5(taken)`, so the dues add up to the rounded line (`tests/split_payment.rs`). After a part the method stays selected for the next one.

### Split bill, one ticket per person (UC4103bis)
- `commands/bill_split.rs`, migration 109 (`schema_split.rs`: `bill_splits`, `bill_split_lines`, `bill_split_entries`). `start_bill_split(order_id, units)` registers what the table has not sent yet (P), then makes a draft bill: an order of its own with whole units of the table's lines (the options of a weighed bowl follow it). It goes through the ordinary checkout; its N carries the table's cost center and reference (`O<table order id>`). The units leave the table in the archive transaction of that N, so a lost answer, a refusal or a crash leaves the table as it was. While a draft waits, the table and the bill are fixed (`bill_split_open`); `cancel_bill_split`, opening the table again or a restart gives the draft up, unless a card was charged for it or its sale waits for the FDM. `get_open_bill_split` takes the table's or the bill's id. The last bill is the table's ordinary checkout and carries the remaining cents of a shared discount. Refund, invoice and copy work per ticket. Refused: a takeaway, an online order, a bill of a bill, a table with a charged card (`bill_split_not_a_table`, `eft_payment_not_usable`), everything or nothing picked (`bill_split_invalid`). Tests: `tests/bill_split.rs`.
- Android only: "Par plats" in the checkout of a table offers "Ticket séparé pour cette part"; after the payment the table's checkout opens again by dishes. The Vue checkout does not offer it (`src-tauri/LINUX_RELEASE_GAP.md`).

### Cash drawer with a movement, ticket by number (in the certified binary)
- `money_in_out(.., open_drawer)` (UX audit R3, `commands/financial.rs`): the cash tab records a movement and opens the drawer in the same tap. The engine signs the F movement and then kicks the drawer once (`DrawerAfter::Kick`; every other caller uses `Leave`); NO `signDrawerOpen` is signed beside it. Spec basis: POS description v2.2, DRAWER_OPEN is the opening "en dehors des ventes" and `drawersOpenCount` counts openings without a recorded operation; producers' FAQ Q405 says a `signDrawerOpen` is not needed before a `signMoneyInOut`. A refused movement never kicks the drawer, a retried one keeps a single kick, and the drawer count (M133) never kicks it; the "Ouvrir le tiroir" button (`open_drawer_fiscal`) stays.
- `find_ticket_by_number` (UX audit R2, managers only, `commands/refund.rs`): finds a sale or pre-bill of the archive by its printed ticket number (what the customer shows) and returns the copy row, the refund row and, for a sale that cannot be refunded, the code `refund_sale` would give (new `refund_already_done` for a sale refunded in full), at most 10 matches because N, P and T each count their own numbers. The Tickets tab keeps the latest sales by default; "Plus ancien" grows the limits by 20 (`tests/ticket_by_number.rs`).

### Gift vouchers (in the certified binary, multi-purpose, off by default)
- Multi-purpose vouchers, MPV (decisions V12-D24 to D31; migration 63: system category 990000 and item 990001 `pili:gift-voucher` VAT X department `GV`, append-only `gift_vouchers`, `gift_voucher_movements`, `gift_voucher_prints`). Setting `gift_vouchers` in `owner_settings` (`{enabled, validity_months 12 to 36, max_amount_cents}`). Sale: `add_gift_voucher_line` adds a fixed-quantity line of the system product; the code (12 digits, 10 random + 2 check digits `97 - n mod 97`) is drawn at prepare and kept in `PendingContext::Sale`, so a late FDM answer creates the same voucher; vouchers and movements are written only in `signing::apply`. Use: `PaymentMethod::GiftVoucher` = `VoucherStore` payment line ("8", "Gift voucher", MANUAL, exact, never rounded, stored as `other`), `PaymentPart.gift_voucher_id`, the part is the smaller of balance and rest; checks under the sign guard (`gift_voucher_not_found`, `_not_usable`, `_expired`, `_insufficient`, `_payment_invalid`). Lookups are throttled (5 failures a minute) and masked everywhere but the printed voucher; a sale that sells a voucher is paid in cash or by card only. Refund of an unused voucher sale cancels the voucher, of a used one is refused (`gift_voucher_used`); refund of a voucher-paid sale stays cash. Engine `commands/gift_vouchers.rs`: `get_gift_voucher_settings`, `set_gift_voucher_settings` (admin), `add_gift_voucher_line`, `lookup_gift_voucher`, `list_gift_vouchers` (admin), `print_gift_voucher` (admin, DUPLICATA). Voucher and balance slips in `pos-print/src/gift_voucher.rs`; the voucher slip and its DUPLICATA print a CODE128 barcode of the 12 digits under the code (UX audit P7: `EscPosBuilder::barcode_code128_digits`, `GS k 73` code set B with ASCII digits so no raw value 0 to 99 can look like a command to a byte reader, module width 2 = 334 dots, inside 58 mm). In the checkout voucher dialog a USB scanner in keyboard wedge mode (digits then Enter) fills the code and looks it up at once; the code stays masked on screen. While the dialog is open it claims the scans (Vue `utils/scanClaim.ts`, `composables/useVoucherScanner.ts`; Compose `ScanClaims.kt`, `KeyWedgeSource.claim()`), so the badge reader stands aside and a voucher barcode is never taken for a badge; the claim works with the badge reader setting off. Both UIs: "Bon cadeau" button and voucher line on the order screen, method and code dialog at checkout, Reports tab "Bons cadeaux", Settings panel; UC260 to UC262 replayed (`spf_e2e_gift_vouchers.rs`). SPV (UC270, UC271), voucher to cash (UC4105) and refund to a voucher are not offered in v1.0.0; dossier annex `docs/SUBMISSION_ARTIFACTS/BONS_CADEAUX_FR.md` (and `docs/android/dossier/BONS_CADEAUX_FR.md`).

### Payment terminal (EFT)
- With a `scale` section in `pos.json` (`tcp_address`, `price_digits`, `check_values`, `weigh_timeout_ms`; `crates/pos-scale`, Dialog 06) a product `sold_by_weight` is sold through `scale_start_weighing`: the engine sends the price per kilo, waits for a stable load and writes the line from the scale's answer, with its proof in `scale_weighings`. A weighing is a line of quantity 1 with `weight_grams` and `weighed_amount_cents`, signed as `quantityType: KILOGRAM`; it cannot change and is refunded whole. Without the section such a product stays off sale. TCP only so far, and the software check answers with the fixed `check_values`: never tried on a real scale. Decisions WGT-D1 to D8, note `docs/internal/design/BALANCE_DIBAL_FR.md`.
- With a `payment_terminal` section in `pos.json` (`worldline_terminal_api`, `ccv_payment_api` or `ccv_opi`; drivers in `crates/pos-eft`; `ccv_opi`, never run against a real CCV terminal, is refused unless `accept_unvalidated_driver: true`) the till asks the card terminal for the amount instead of the operator typing the card: `eft_pay`, `eft_abort`, `eft_check` (any user), `list_eft_payments` (`commands/eft.rs`; errors `eft_not_configured`, `eft_amount_invalid`, `eft_pending`, `eft_busy`, `eft_unreachable`, `eft_rejected`, `eft_payment_not_usable`, `eft_below_charged`, `eft_edit_pending`; an order edit may not bring the total under its approved unused card payments). `get_settings` tells the UI which kind is linked (`paymentTerminal`); without it nothing changes (manual card, `MANUAL`, `CARD_DEBIT`).
- `list_unsettled_card_payments` (`UnsettledCardPayment`: payment_id, order_id, order_type, table_number, amount_cents, brand, created_at) lists the approved card payments no sale has settled yet: the Z step of both UIs warns about them (never blocks) and the table plan / takeaway list mark their orders.
- `check_payment_terminal` (`PaymentTerminalStatus`: configured, kind, connected, busy, detail) feeds the header light and the start-up row, only when configured; it never charges and never probes while a payment holds `AppState::eft_line` (answers busy).
- Every payment is stored in `eft_payments` (migration 27) BEFORE the terminal is called; at start a `sent` row becomes `unknown`. Nothing is charged unless the FDM is operational right now (AM art. 14). A payment in flight (`sent`) blocks every payment; an `unknown` one blocks only its own order's payments and sale until `eft_check`, or until a manager (PIN) settles it by hand from the terminal's journal, `declined` or `approved` with reference, card kind and brand (`eft_resolve_by_hand`, error `eft_resolution_invalid`, append-only `eft_manual_resolutions`, migration 107); an approved payment must be used by the sale (`PaymentPart.eft_payment_id`, exact amount) or the sale is refused. The signed line is `AUTOMATIC` with the terminal's card type (ids 2/6/7; a meal-voucher brand, exact match on Edenred, Pluxee, Monizze or Payflip after `pos_eft::brand::normalize`, is `CHEQUE_MEAL` id 3 "Meal voucher", the manual meal voucher's identity, and `EftPayment.meal_voucher` is true), the brand as `provider`, the terminal's id as `reference`; payments are marked used in the sale's commit. Card payments are never rounded; refunds stay cash; reversing an approved payment is not supported yet.
- Tests use `Terminal::scripted` through the `eft-scripted` feature of `pos-engine` (testkit only): `crates/pos-engine/tests/eft_*.rs`.

### Switching staff with one tap (in the certified binary, off by default)
- Owner's decision of 2026-12-22, screens on Android only: with the option on (`owner_settings` key `staff_switch`, a manager), the PIN or the badge is asked at the start and at the end of a shift, and in between one tap on a name opens the session, managers included. `commands/staff_switch.rs`: `get_staff_switch` (no session needed: `enabled`, `ready` = the INSZ a tap logs in), `set_staff_switch` (manager), `switch_user(insz)` (registers the active order in the name of the one who leaves, then opens the next session with no active order; `staff_switch_off`, `pin_required`, `staff_switch_payment`). `covers(insz)` is the one rule: option on, identified on this business day (in memory, `SessionRules`, so a restart asks again), on shift, no shift ended since, PIN not set by a manager nor badge removed since. It lets `login` go without a PIN, and stands in for the manager's PIN of a discount (`pin_reused` in the trail), an unpaid sale, a payment correction and the training mode (`access::trusted_operator`, an absent PIN answers `pin_required` otherwise). Setting a PIN (one's own needs the current one), creating a manager, linking a badge and ending a shift always ask for the PIN (`work_out` answers `pin_required`). Every event names the person of the open session (`tests/staff_switch.rs`). Decisions SW-D1 to D6 in `docs/android/DECISIONS.md`.

### Forgotten end of shift (in the certified binary)
- `commands/forgotten_shifts.rs`, migration 112 (`shift_departures`, append-only). An open shift started on an earlier business day (`day_end_hour`) is forgotten. Nothing is signed at night and no alert is sent (owner's choice). `get_forgotten_shift` (staff, `None` in training) tells the screen after a login; `close_forgotten_shift(left_at "HH:MM")` keeps the hour the person left at, signs their departure (`signWorkOut`, dated of now: the POS never signs an hour that is not now) and queues their arrival like a login does; "Plus tard" is allowed and asks again at the next login. `list_forgotten_shifts` and `set_shift_left_at` (manager): the shifts of 62 days that ran over the end of their day, and their hour (error `shift_left_at_invalid`: after the arrival, before the end of that business day). A badge scan of somebody with a forgotten shift signs the departure then the arrival; the hour is left to a manager. The hour never reaches a signed request (`tests/forgotten_shifts.rs`). Screens on Android only.

### Remote support
- RustDesk, on demand: the logged-in manager starts it with their PIN, a red band shows on every screen, anyone stops it, two hours at most (`commands/support.rs`). Linux: the engine runs the program (`SupportProgram::Process`, `deploy/REMOTE-OPS.md`). Android: RustDesk is another app that the shell opens and closes (`SupportProgram::Shell`, `platform/support/`); the device owner keeps it suspended and stopped outside a session, and the installer puts it on with `scripts/android/install_remote_support.sh` before `dpm set-device-owner`. `docs/android/REMOTE_SUPPORT.md`, decisions RS-D1 to D8.

### Staff badges (in the certified binary, off by default)
- A staff badge (card or fob) registers presence from any screen and, optionally, replaces the PIN at login for cashiers and waiters. Per-installation setting `badge_settings.reader` (`off` default, `usb`, `nfc`), `login_enabled` (default off) and the USB wedge timing, changed by a manager only, every change in the append-only `badge_log`. Off: nothing reads badges and every badge command is refused (`badge_reader_off`). The engine does not know the hardware: the Android UI offers "NFC intégré" only when the device reports `FEATURE_NFC` (the Sunmi D3 Pro main unit has none; a USB HID wedge reader that types the UID then Enter works on Linux and Android); the Vue UI offers USB only.
- Only a keyed hash is stored: `HMAC-SHA256(key, "pili-badge/1\n" + token)` (`crates/pos-engine/src/badge_key.rs`), the key is 32 random bytes in `<data_dir>/badge.key` (mode 0600), outside `pos.db`, so never in the backups or the exports. The raw UID reaches no table, log or event (journals carry a 12 character `badge_ref`). A lost key revokes every badge (`key_changed`); an unreadable key refuses (`badge_key_unavailable`).
- Six commands (`commands/badges.rs`, wrappers in `src-tauri/src/ipc/badges.rs`, FFI in `android/rust/pos-ffi`): `get_badge_settings`, `set_badge_settings` and `list_badges` (manager), `link_badge` (manager + own PIN), `revoke_badge` (manager), `badge_tap(token, end_shift)` (no session needed: the badge is the identification). A scan with a session open toggles the badge holder's presence through `social::sign_work_event` (the S event is the employee's, byte for byte M140/M141) without touching the operator's session; on the login screen it logs a cashier or waiter in (the PIN login minus the PIN check) when `login_enabled`; a manager's badge only answers `pin_required` (managers always need the PIN); in "Fin de service" mode it clocks out only. Training refuses a presence toggle (`presence_training`), FDM down gives `presence_failed` with the FDM text and nothing is buffered, a repeat of the same badge is ignored for `EngineTimers.badge_repeat` (10 s). Decisions: `docs/android/DECISIONS.md` L5-*; plan `docs/android/phases/LANE_NFC.md`.

---

## Key Decisions Log

| Decision | Choice | Rationale |
|----------|--------|-----------|
| App framework | Tauri v2 | Native performance, Rust backend, small binary, kiosk-ready |
| Local DB | SQLite | Embedded, zero-config, crash-safe, perfect for single-terminal POS |
| Frontend | Vue 3 + Composition API | Familiar stack (Nuxt 3 on other TSB projects), reactive, SFC scoped styles, Pinia for state |
| FDM protocol | GraphQL client | SCE 2.0 spec mandates GraphQL for POS↔FDM communication |
| Money type | i64 eurocents | Never use floats for financial calculations |
| Printer protocol | Raw ESC/POS | Direct binary commands, no driver dependency, works on any thermal printer |
| OS | Debian + Cage | Minimal attack surface, auto-starts in kiosk mode, no desktop clutter |
| FDM vendor | module2 (PRACSYS) | free online simulator with developer portal (error simulation, logs), readable docs; standard GraphQL protocol = no lock-in |
| CJK fonts | Noto Sans CJK SC | Free, comprehensive Chinese simplified coverage for menu items. Staff is Chinese-speaking. |

---

## Development Environment

- Dev machine: macOS or Linux desktop
- `cargo tauri dev` for hot-reload development
- Mock FDM: implement a local mock server that simulates GraphQL responses
- Live FDM: `scripts/live_fdm.sh` against the module2 simulator
- SQLite DB file: `~/.local/share/pili-pos/pos.db` (dev) or `/var/lib/pili-pos/pos.db` (prod)

---

## Commands Reference

```bash
# Setup workspace
cargo init --name pili-pos
cargo tauri init

# Dev mode
cargo tauri dev

# Build release
cargo tauri build --target x86_64-unknown-linux-gnu

# Run tests (the integration tests are in crates/pos-engine/tests)
cargo test --workspace

# Certification build tests (cert feature set, online orders and invoicing in)
cargo test -p pili-pos --no-default-features --features cert
cargo test -p pos-engine --no-default-features --features cert

# IPC wrappers: each one a single engine call, command map
python3 scripts/android/check_ipc_wrappers.py
python3 scripts/android/check_ipc_wrappers.py --map

# Live FDM (module2 simulator, by hand only, never in CI; reads .env.live)
scripts/live_fdm.sh

# The POS against the program of the Pili FDM (needs a checkout of pili-fdm, PILI_FDM_DIR)
scripts/pili_fdm_tests.sh

# Online orders end to end with the real binary against the fake pili-api (pos-pili-api-mock),
# ui/e2e/real-binary/online_orders.test.mjs; logs in target/e2e-online-orders/logs
scripts/e2e_online_orders.sh             # in Docker
scripts/e2e_online_orders.sh --native    # on a Linux host with Xvfb, WebKitWebDriver, tauri-driver, sqlite3

# Mock peripherals: FDM + email API on :8081, printer on :9100, :9143 (TLS) and :9443 (ePOS-Print) (jobs on :9180)
cargo run --package pos-fdm-mock
cargo run --package pos-printer-mock

# Format
cargo fmt --all

# Lint
cargo clippy --workspace -- -D warnings
```
