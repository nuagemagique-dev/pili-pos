# Catalog sync step 4: the Android (Compose) work

Status: done (2026-12-16), compiled and tested with the Android SDK on branch `feat/catalog-sync`.
The panel is `feature/settings/menusync/` (third column of the settings screen, after the badge
panel), the export block is gone from the online orders panel, and the menu editor sends `base`,
reloads on `menu_changed_meanwhile` and shows the remote change notice. Section 4.5 is done: the
FFI now has `PosEvent::MenuChanged { applied, sold_out }`; the screens re-fetch on it as on
`Resync` (`PosEvent.refetches`), and the editor reacts only when `applied > 0`, so sold-outs alone
never show its notice. The sections below are the spec as it was written before the work.

Owner decision (Bruno, 2026-12-12): the menu sync must be usable from the POS and from the
dashboard. Contract: `docs/internal/design/EXTERNAL_ORDERS_API.md` section 5.

pili-api step 6b (2026-12-12) added, on the engine, the FFI and the Vue panel: the changes held
for a manual link in the dashboard (`waitingLink`, `waitingKeys`), the publish to the platforms
asked for by the button (`publish`, `publishSkipped`) and the dashboard's sold-outs. The Compose
panel needs the rows marked "6b" below.

## 0. Before anything

1. Regenerate the UniFFI bindings and the API dump: the FFI gained `syncCatalogNow()`,
   `catalogSyncStatus()`, the records `CatalogSyncOutcome`, `CatalogSyncStatus`, `RefusedChange`,
   `PublishState`, `WaitingEntry` (6b; `CatalogExportOutcome` also gained `publish`),
   and a trailing `base: AdminX? = null` on `SaveCategoryInput`, `SaveProductInput`,
   `SaveModifierGroupInput`, `SaveModifierInput` (default `null`, so the current positional
   call sites still compile). Update `android/pos-core/api/pos-core.api` (the Gradle API dump
   task); `scripts/android/check_ui_parity.py` reads it and today reports `not-in-ffi` for
   `catalog_sync_status`, `sync_catalog_now` (new) and `online_orders_status`,
   `pull_online_orders` (already stale before step 4).
2. The strings are generated already (`node scripts/android/vue_to_android.mjs --write` was run):
   every id below exists in `res/values{,-en,-zh}/strings_vue_settings.xml` and
   `VueStringIds.kt`. Use them through `vueText(...)` / `entry.catalog().text(...)` like the other
   panels. Do not hand-edit the generated files.

## 1. Engine contract (what the Kotlin calls)

`posEngine.catalogSyncStatus(): CatalogSyncStatus` (managers only, `blocking`; a cashier gets
`forbidden`, so the panel is never created for one):

| field | meaning |
| --- | --- |
| `configured` | the installation has a `pili_api` section: show the panel (managers) |
| `baseline` | `none`, `pending_pull`, `done` |
| `pending` | POS changes waiting to be sent |
| `lastSyncAt` | SQLite UTC `YYYY-MM-DD HH:MM:SS` of the last push or pull that went through, or null |
| `error` | null, `hubrise_not_connected` (token refused), or one of the menu sync codes below |
| `errorDetail` | the detail of every code but `hubrise_not_connected` |
| `held` | dashboard changes waiting for a parent entry |
| `rejected` | dashboard changes the POS refused |
| `refused` | the last 20 changes `superseded` or `invalid`, both origins, newest first |
| `waitingLink` | 6b: POS changes held because their entry waits for a manual link in the dashboard (not in `pending`; they go by themselves once linked) |
| `waitingKeys` | 6b: `WaitingEntry` (`entity`, `key`, `name` nullable, `message` nullable), the entries waiting for that link, at most 20 |
| `publish` | 6b: `PublishState?`, the last publish request: `requestId`, `requestedBy`, `requestedAt` (SQLite UTC), `state` (`sending`, `queued`, `held`, `published`, `failed`), `reason`, `publishId`, `changesVersion`, `publishedAt` (RFC 3339), `error`, `errorCode`, `checkedAt` |

`RefusedChange`: `origin` (`pos` / `dashboard`), `entity` (`category`, `item`, `group`,
`option`), `key`, `name` (nullable), `field` (`price_cents`, `names.fr`, ..., `_create`),
`value` (JSON text cut to 120 characters, null for `_create`), `outcome` (`superseded` /
`invalid`), `reason` (nullable), `at`.

`posEngine.syncCatalogNow(): CatalogSyncOutcome` (managers, `spawn`): ends the push backoff
(under the engine's PUT lock) and runs one pass (baseline if needed, push, pull), online orders
on or off. Fields: `baselineSent`, `sent`, `appliedRemote`, `superseded`, `invalid`, `received`,
`appliedLocal`, `keptLocal`, `held`, `rejected`, `pending`, `snapshotApplied` (pili-api already
had a menu and it was merged in this pass), `snapshotKeptLocal`, `snapshotPushedCreates`,
`baseline` (`none`, `pending_pull`, `done`, after the pass), `firstSyncDone` (the first sync was
completed by this pass), `waitingLink`, `publish` (6b: the publish request this press made, or
null), `publishSkipped` (6b: `first_sync` when the first sync was not done before this press,
`incomplete` when the pass left an error or pending changes; then no publish was asked for),
`error`, `errorDetail`. A failure of the pass is NOT an exception: the
outcome carries its code with `errorDetail`. Exceptions (`PosException.Coded`): `not_logged_in`,
`forbidden`, `hubrise_not_configured`, `config_pili_api|detail=...`, `hubrise_not_connected`,
`internal_error`.

Menu sync error codes (in `EngineErrorCodes.HUBRISE`, texts `err_<code>` generated, none of them
about online orders):

| code | when | panel state |
| --- | --- | --- |
| `hubrise_unreachable` | the network only (pili-api not reached); the panel and the toast use `menu_sync_unreachable` (`detail`) instead of the online orders text | `Offline` |
| `catalog_sync_refused` | pili-api refused the request (a 4xx other than 401, 413, 429) | `Error` |
| `catalog_sync_held` | 429, 413, or pili-api settled none of the changes: the queue waits, retried by itself | `Held` |
| `catalog_sync_failed` | anything else: a 5xx, an unreadable answer or snapshot, a local fault | `Error` |

`exportCatalog()` stays in the engine for compatibility; no screen calls it any more.

## 2. The panel "Synchronisation du menu"

New package `feature/settings/menusync/`: `MenuSyncState.kt`, `MenuSyncViewModel.kt`,
`MenuSyncSection.kt`, mirroring `ui/src/stores/catalogSync.ts` and
`ui/src/components/CatalogSyncPanel.vue`.

Placement: `SettingsScreen.kt`, third column, right after the menu editor row/panel
(`settings.menu`), before the owner alerts. Created for managers only. Shown while
`status == null` (loading or load error) or `status.configured`; hidden only once a status says
`configured == false`. Independent of the online orders switch (`IntegrationsStore`). Created like the alerts panel:
`val menuSyncModel = viewModel { MenuSyncViewModel(entry) }`, state collected, callbacks object
`MenuSyncCallbacks(onSyncNow)`.

State (`MenuSyncUiState`): `status: CatalogSyncStatus?`, `syncing: Boolean`,
`lastOutcome: CatalogSyncOutcome?`, `loadError: String?`, `isManager`.

`syncStateOf(status)` (pure, unit-tested, same order as Vue):
`null` or `!configured` -> `Off`; `error == "hubrise_not_connected"` -> `Auth`;
`"hubrise_unreachable"` -> `Offline`; `"catalog_sync_held"` -> `Held`; any other error -> `Error`;
`baseline != "done"` -> `First`; `pending > 0` -> `Pending`; else `Ok`.

Loading and error states (the panel never just disappears):
- `status == null && loadError == null`: a loading row (small spinner, `menu_sync_loading`),
  nothing else under the help text.
- `loadError != null`: a red banner `menu_sync_load_failed` followed by the error text, with a
  `menu_sync_retry` button (min 48 dp) that calls `load()`. With a previous status the rest of the
  panel stays under it.

Polling: while the section is in composition, `load()` every 30 s
(`LaunchedEffect(Unit) { while (true) { delay(30_000); model.load() } }`, cancelled when it
leaves the composition; same pace as the engine's worker and the Vue `STATUS_REFRESH_MS`), plus
the event and the press reloads below.

Test tags are the Vue `data-testid`s with `-` replaced by `_` (the convention of the other
panels).

Texts (string ids, all present):

| element | id | test tag (Vue `data-testid`) |
| --- | --- | --- |
| title | `menu_sync_title` | `menu_sync_panel` (the section; `menu-sync-panel`) |
| help | `menu_sync_help` | |
| loading row | `menu_sync_loading` | `menu_sync_loading` |
| load error banner and its button | `menu_sync_load_failed` + the error text; `menu_sync_retry` | `menu_sync_load_error`, `menu_sync_retry` |
| state pill Ok / Pending / Offline / Held / Error / Auth / First | `menu_sync_state_ok`, `menu_sync_state_pending` (`count`), `menu_sync_state_offline`, `menu_sync_state_held`, `menu_sync_state_error`, `menu_sync_state_auth`, `menu_sync_state_first` | `menu_sync_state` |
| second pill, state not Ok nor Pending with pending > 0 | `menu_sync_state_pending` (`count`) | `menu_sync_pending` |
| last sync row | `menu_sync_last`, value `formatDayTime` in Europe/Brussels, else `menu_sync_never` | `menu_sync_last` |
| error banner | `hubrise_unreachable` -> `menu_sync_unreachable` (`detail`); else the coded error through the error catalog: `<code>` or `<code>|detail=<errorDetail>` (replace `|` in the detail by `/`) | `menu_sync_error` |
| held banner (held > 0) | `menu_sync_held` (`count`) | `menu_sync_held` |
| rejected banner (rejected > 0) | `menu_sync_rejected` (`count`) | `menu_sync_rejected` |
| 6b: waiting banner (waitingLink > 0) | `menu_sync_waiting_link` (`count`) | `menu_sync_waiting_link` |
| button | `menu_sync_action`; while running `menu_sync_running` with a spinner, disabled | `menu_sync_now` |
| list title | `menu_sync_refused_title` | |
| list | one row per `RefusedChange` | `menu_sync_refused`, rows `menu_sync_refused_<index>`, the time `menu_sync_refused_at` |
| 6b: publish title (shown when `baseline == "done"`), before the waiting list | `menu_sync_publish_title` | `menu_sync_publish` (the row) |
| 6b: publish pill | null -> `menu_sync_publish_none`; `sending` -> `menu_sync_publish_sending`; `queued` -> `menu_sync_publish_queued`; `held` -> `menu_sync_publish_held` (`reason` = reason ?: error ?: `—`); `published` -> `menu_sync_publish_published` (`at` = `publishedAt` as `formatDayTime`, else `—`); `failed` -> `menu_sync_publish_failed` (`reason` as for held). Green when published, red when failed, else amber | `menu_sync_publish_state` |
| 6b: who asked | `menu_sync_publish_by` (`name` = `requestedBy`, `at` = `requestedAt` as `formatDayTime`) | `menu_sync_publish_by` |
| 6b: waiting list title and rows, before the refused list | `menu_sync_waiting_keys_title`; a row: name or `"<menu_sync_entity_<entity>> · <key>"`, then `message` when present | `menu_sync_waiting_keys` |

Pill colours: Ok green (`accent-success`), Auth and Error red (`accent-danger`), the rest amber
(`accent-warning`); error banner red for Auth and Error, amber otherwise. Button min height 64 dp, full
width, `bg-surface` like the other settings actions (not Volt).

A refused row: name = `name` or `"<menu_sync_entity_<entity>> · <key>"`; origin right-aligned
`menu_sync_from_pos` / `menu_sync_from_dashboard`; second line the field label then
`" → <value>"` when `value != null`; third line `menu_sync_superseded` or `menu_sync_invalid`
then `" · <reason>"` when present, then `at` as `formatDayTime` in Europe/Brussels when present
(tag `menu_sync_refused_at`). Field label: `_create` -> `menu_sync_field_create`;
`names.<lang>` -> `menu_sync_field_names` with `lang` = the language name `menu_ed_lang_<lang>`
(raw code when the id does not exist); else `menu_sync_field_<field>` when the id exists, else
the raw field. Value: JSON-parse; field `allergens` -> null `—`, both lists empty
`allergens_none`, else `"<allergens_contains> : <names>"` and `"<allergens_traces> : <names>"`
joined by `" · "`, each code through `allergen_<code>`; `price_cents` number -> the price format
(`12,50`); a boolean -> `menu_sync_yes` / `menu_sync_no`; a JSON string -> the string without
quotes; JSON null -> `—`; else the raw text.

ViewModel:
- `load()` at creation, on `PosEvent.Resync` (the FFI maps the engine's `menu-changed` to
  `Resync { missed = 0 }`; there is no `PosEvent.MenuChanged` variant, see section 4), and after
  every press. A failing load keeps the previous status and sets `loadError`.
- `syncNow()`: ignored while `syncing`; sets `syncing`, calls `syncCatalogNow()`, then always
  `load()`. Toast: outcome with `error != null` -> the same text as the error banner,
  `ToastVariant.Error`, 6 s; else `invalid + rejected > 0` -> `menu_sync_done_refused`
  (`count`), Error, 4 s; else `firstSyncDone` -> `menu_sync_first_done` ("Première
  synchronisation faite"), Success, 4 s; else (6b) `publishSkipped == "incomplete"` ->
  `menu_sync_publish_skipped_incomplete`, Error, 4 s; else `publish` not null and its state
  neither `sending` nor `failed` -> `menu_sync_publish_asked`, Success, 4 s; else
  `menu_sync_done` (`sent`, `received`), Success, 4 s. An exception -> its error text, Error,
  6 s.

## 3. The online orders panel

Remove the catalog block from `HubriseSection.kt` (the `catalog_export_title` section label,
help, `catalog_exported_at` row, `catalog_export_error` banner, `catalog_export_issues` list and
the `catalog_export` button), `HubriseCallbacks.onExport`, `HubriseViewModel.exportCatalog()`,
`HubriseUiState.exporting` and `lastExport`, and the `onExport = model::exportCatalog` line in
`SettingsScreen.kt`. Update the KDoc that lists the test tags. After that, the strings
`catalog_export_*` have no Kotlin user: remove them from `ui/src/i18n-webshop.ts` and run
`node scripts/android/vue_to_android.mjs --write` (they were kept only so this Kotlin keeps
compiling).

## 4. The menu editor (`feature/settings/menu/`)

1. `base`: DONE (compile check pending). `MenuForm` carries `baseCategory`, `baseProduct`,
   `baseGroup`, `baseOption` (the row as `formOf` built the form from it; null for a new entry),
   and `send(form)` passes `base = form.baseX` to the four `Save*Input`s. The engine writes only
   the fields changed from `base`. Engine safety net for a client without a base: once the
   first sync is done, a field the save changes whose last change is a dashboard edit received
   less than 10 minutes ago is refused, `menu_changed_meanwhile`.
2. `menu_changed_meanwhile`: in `save()`'s `onFailure`, when the failure's code is
   `menu_changed_meanwhile`, call `load()` and reopen the same entry from the new menu (same
   rule as `afterSave`'s reopen), then show the error text (`err_menu_changed_meanwhile`, already
   generated) in the form and as the error toast.
3. Allergens only when changed: `sendAllergens` already compares the draft with the stored
   allergens; also compare with the allergens as the form loaded them (Vue
   `saveAllergens(type, id, isNew)`: skip when not new and the draft equals the loaded value),
   so a form left untouched never writes allergens over a dashboard change. Same for the course
   (`sendCourse` compares already).
4. Remote change while editing (as `MenuEditorView.vue`): collect `entry.events()` in the
   ViewModel; on `PosEvent.Resync` (the engine's `menu-changed`): if the open form is dirty (any
   field differs from its `base`, or a new entry, or the allergen / course draft differs) or a
   save runs, set `remotePending = true` and do nothing else; otherwise `load()` and reopen.
   The Vue editor ignores a `menu-changed` that carries only dashboard sold-outs (`applied` 0,
   `soldOut` > 0); the FFI maps both to the same `Resync`, so the Compose editor would show its
   notice for a sold-out too: pass the counts through `PosEvent` (or a sold-out event of its
   own) when this step is done.
   `remotePending` stays until the menu is read again (every successful `load()` clears it).
   When the form closes (`cancel`, history) or another form opens while it is set, `load()`
   then, and reopen the newly opened entry from the new menu when it is not dirty. The notice is
   derived, `remotePending && dirty`, a small amber row above the error line: for an existing
   entry text `menu_ed_remote_notice` and a button `menu_ed_remote_reload` (min 48 dp) that
   `load()`s and reopens the entry (the edit is dropped); for a new entry text
   `menu_ed_remote_notice_new` and no button. Test tags `menu_ed_remote`,
   `menu_ed_remote_reload`.
5. Event variant: the FFI keeps `EngineEvent::MenuChanged -> PosEvent::Resync { missed: 0 }`
   (`android/rust/pos-ffi/src/events.rs`). A real `PosEvent.MenuChanged(applied)` variant was
   not added in step 4 because every exhaustive `when` over `PosEvent` would need the SDK to
   check. If it is added later, the editor and the panel listen to it instead of `Resync`.

## 5. Tests and goldens

Unit (JVM) tests, next to the existing ones in `app/src/test/kotlin/.../feature/settings/`:
- `menusync/MenuSyncStateTest.kt`: `syncStateOf` for each case of section 2 (same cases as
  `ui/src/stores/catalogSync.test.ts`, the held and error states included), the coded error
  (`|` replaced), the toast choice (first sync done).
- `menusync/MenuSyncViewModelTest.kt` (fake gateway like `HubriseTestSupport.kt`): load at
  start; one call for two presses while running; status read again after success and after a
  refusal; `hubrise_unreachable` outcome -> error toast with the menu text and the detail;
  Resync reloads; a failing load keeps the status and sets `loadError`, retry clears it.
- `menusync/MenuSyncSectionTest.kt` (Compose UI test): the loading row before the status; the
  load error with its retry; hidden only once not configured; a cashier never gets the section;
  shown with online orders off; the seven state texts and the error texts of the three
  `catalog_sync_*` codes (none mentions online orders); last sync in Brussels time
  (`2026-12-12 09:05:00` -> `12/12 10:05`); spinner and disabled button while running; the
  refused rows (`Maki saumon · Tableau de bord · TVA sur place → E · Refusée · vat_code: E`,
  and a nameless `Produit · pos-i13 · Caisse · prix → 12,50 · Une modification plus récente a
  gagné`, with their times), booleans as Oui / Non, `nom (chinois)`, the allergen summary; the
  held and rejected banners; the 30 s polling (virtual time). Mirror `ui/e2e/menu-sync.spec.ts`.
- `HubriseSectionTest.aManagerExportsTheCatalogByHand` and the export cases of
  `HubriseViewModelTest`: delete; add one that the `catalog_export` tag is absent.
- `menu/MenuEditorViewModelTest.kt`: `base` sent as loaded (product, option) and null for a new
  entry (category, group) is asserted already (section 6); still to add: `menu_changed_meanwhile`
  reloads and reopens with the error; Resync with a dirty form sets the pending flag and does
  not call `menuAdminGet`, with a clean form reloads; opening another form or closing it while
  the flag is set calls `menuAdminGet`; the reload button; a product saved with untouched
  allergens does not call `setAllergens`.
- `menu/MenuEditorContentTest.kt`: the notice row and its button; a new entry's notice
  (`menu_ed_remote_notice_new`, no button).

Goldens (Roborazzi, `app/build.gradle.kts`): record a new golden for the settings third column
with the panel in state Ok and one in state Offline with two refused rows (fr and zh), and the
menu editor product form with the notice; re-record the online orders panel golden (export block
gone). Run the record task, review the images, commit them.

Then: `python3 scripts/android/check_ui_parity.py --strict` must list `catalog_sync_status` and
`sync_catalog_now` as CALLED; remove their two `pending:P5b-settings` lines from the
`ui-parity` block of `docs/android/PARITY.md` and update the CatalogSyncPanel row of
`docs/android/parity/settings.md` with the Kotlin files.

## 6. Kotlin already edited here (compile check pending)

No Android SDK on the machine that made these edits: compile and run the tests below first.

- `feature/settings/menu/MenuEditorState.kt`: `MenuForm` gained `baseCategory: AdminCategory?`,
  `baseProduct: AdminProduct?`, `baseGroup: AdminGroup?`, `baseOption: AdminOption?` (default
  null); the four `formOf(...)` set them to the row they read.
- `feature/settings/menu/MenuEditorViewModel.kt` `send(form)`: `base = form.baseCategory` /
  `baseProduct` / `baseGroup` / `baseOption` as the named last argument of
  `SaveCategoryInput`, `SaveProductInput`, `SaveModifierGroupInput`, `SaveModifierInput` (the
  UniFFI records' trailing `base: AdminX? = null`).
- `app/src/test/.../menu/MenuEditorViewModelTest.kt`: `assertEquals(makiProduct,
  input.captured.base)`, `assertNull(input.captured.base)` (new category),
  `assertNull(group.captured.base)` (new group), `assertEquals(sojaOption,
  option.captured.base)`.

