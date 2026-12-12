# Catalog sync step 4: the Android (Compose) work

Status: to do in a session with the Android SDK. The engine, the Tauri shell, the FFI (Rust) and
the Vue UI are done (branch `feat/catalog-sync`, step 4). Nothing below was compiled here: no
Android SDK on the machine that wrote it. The Kotlin side today still calls `exportCatalog()` and
writes every menu editor form whole (no `base`).

Owner decision (Bruno, 2026-12-12): the menu sync must be usable from the POS and from the
dashboard. Contract: `docs/internal/design/EXTERNAL_ORDERS_API.md` section 5.

## 0. Before anything

1. Regenerate the UniFFI bindings and the API dump: the FFI gained `syncCatalogNow()`,
   `catalogSyncStatus()`, the records `CatalogSyncOutcome`, `CatalogSyncStatus`, `RefusedChange`,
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

`posEngine.catalogSyncStatus(): CatalogSyncStatus` (any logged-in user, `blocking`):

| field | meaning |
| --- | --- |
| `configured` | the installation has a `pili_api` section: show the panel (managers) |
| `baseline` | `none`, `pending_pull`, `done` |
| `pending` | POS changes waiting to be sent |
| `lastSyncAt` | SQLite UTC `YYYY-MM-DD HH:MM:SS` of the last push or pull that went through, or null |
| `error` | `hubrise_not_connected` (token refused) or `hubrise_unreachable`, or null |
| `errorDetail` | the detail of `hubrise_unreachable` |
| `held` | dashboard changes waiting for a parent entry |
| `rejected` | dashboard changes the POS refused |
| `refused` | the last 20 changes `superseded` or `invalid`, both origins, newest first |

`RefusedChange`: `origin` (`pos` / `dashboard`), `entity` (`category`, `item`, `group`,
`option`), `key`, `name` (nullable), `field` (`price_cents`, `names.fr`, ..., `_create`),
`value` (JSON text cut to 120 characters, null for `_create`), `outcome` (`superseded` /
`invalid`), `reason` (nullable), `at`.

`posEngine.syncCatalogNow(): CatalogSyncOutcome` (managers, `spawn`): ends the push backoff and
runs one pass (baseline if needed, push, pull), online orders on or off. Fields: `baselineSent`,
`sent`, `appliedRemote`, `superseded`, `invalid`, `received`, `appliedLocal`, `keptLocal`, `held`,
`rejected`, `pending`, `error`, `errorDetail`. A server out of reach is NOT an exception: the
outcome carries `error = "hubrise_unreachable"` with `errorDetail`. Exceptions
(`PosException.Coded`): `not_logged_in`, `forbidden`, `hubrise_not_configured`,
`config_pili_api|detail=...`, `hubrise_not_connected`, `internal_error`.

`exportCatalog()` stays in the engine for compatibility; no screen calls it any more.

## 2. The panel "Synchronisation du menu"

New package `feature/settings/menusync/`: `MenuSyncState.kt`, `MenuSyncViewModel.kt`,
`MenuSyncSection.kt`, mirroring `ui/src/stores/catalogSync.ts` and
`ui/src/components/CatalogSyncPanel.vue`.

Placement: `SettingsScreen.kt`, third column, right after the menu editor row/panel
(`settings.menu`), before the owner alerts. Shown when `isManager && status?.configured == true`;
independent of the online orders switch (`IntegrationsStore`). Created like the alerts panel:
`val menuSyncModel = viewModel { MenuSyncViewModel(entry) }`, state collected, callbacks object
`MenuSyncCallbacks(onSyncNow)`.

State (`MenuSyncUiState`): `status: CatalogSyncStatus?`, `syncing: Boolean`,
`lastOutcome: CatalogSyncOutcome?`, `loadError: String?`, `isManager`.

`syncStateOf(status)` (pure, unit-tested, same order as Vue):
`null` or `!configured` -> `Off`; `error == "hubrise_not_connected"` -> `Auth`; any other error
-> `Offline`; `baseline != "done"` -> `First`; `pending > 0` -> `Pending`; else `Ok`.

Texts (string ids, all present):

| element | id | test tag |
| --- | --- | --- |
| title | `menu_sync_title` | `menu_sync_panel` (the section) |
| help | `menu_sync_help` | |
| state pill Ok / Pending / Offline / Auth / First | `menu_sync_state_ok`, `menu_sync_state_pending` (`count`), `menu_sync_state_offline`, `menu_sync_state_auth`, `menu_sync_state_first` | `menu_sync_state` |
| second pill, only Offline with pending > 0 | `menu_sync_state_pending` (`count`) | `menu_sync_pending` |
| last sync row | `menu_sync_last`, value `formatDayTime` in Europe/Brussels, else `menu_sync_never` | `menu_sync_last` |
| error banner | the coded error through the error catalog: `hubrise_not_connected` or `hubrise_unreachable|detail=<errorDetail>` (replace `|` in the detail by `/`) | `menu_sync_error` |
| held banner (held > 0) | `menu_sync_held` (`count`) | `menu_sync_held` |
| button | `menu_sync_action`; while running `menu_sync_running` with a spinner, disabled | `menu_sync_now` |
| list title | `menu_sync_refused_title` | |
| list | one row per `RefusedChange` | `menu_sync_refused`, rows `menu_sync_refused_<index>` |

Pill colours: Ok green (`accent-success`), Auth red (`accent-danger`), the rest amber
(`accent-warning`); error banner red for Auth, amber otherwise. Button min height 64 dp, full
width, `bg-surface` like the other settings actions (not Volt).

A refused row: name = `name` or `"<menu_sync_entity_<entity>> · <key>"`; origin right-aligned
`menu_sync_from_pos` / `menu_sync_from_dashboard`; second line the field label then
`" → <value>"` when `value != null`; third line `menu_sync_superseded` or `menu_sync_invalid`
then `" · <reason>"` when present. Field label: `_create` -> `menu_sync_field_create`;
`names.<lang>` -> `menu_sync_field_names` with `lang`; else `menu_sync_field_<field>` when the id
exists, else the raw field. Value: JSON-parse; `price_cents` number -> the price format
(`12,50`); a JSON string -> the string without quotes; JSON null -> `—`; else the raw text.

ViewModel:
- `load()` at creation, on `PosEvent.Resync` (the FFI maps the engine's `menu-changed` to
  `Resync { missed = 0 }`; there is no `PosEvent.MenuChanged` variant, see section 4), and after
  every press. A failing load keeps the previous status and sets `loadError`.
- `syncNow()`: ignored while `syncing`; sets `syncing`, calls `syncCatalogNow()`, then always
  `load()`. Toast: outcome with `error != null` -> the coded error text, `ToastVariant.Error`,
  6 s; else `invalid + rejected > 0` -> `menu_sync_done_refused` (`count`), Error, 4 s; else
  `menu_sync_done` (`sent`, `received`), Success, 4 s. An exception -> its error text, Error, 6 s.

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

1. `base`: keep, per open form, the entry as loaded (`AdminCategory`, `AdminProduct`,
   `AdminGroup`, `AdminOption` from `menuAdminGet`; null for a new entry) in
   `MenuEditorUiState` (e.g. `formBase`), set where the form is opened and where it is reopened
   after a save or a reload. `send(form)` passes it as the last argument (`base = formBase`) of
   the four `Save*Input`s. The engine writes only the fields changed from `base`.
2. `menu_changed_meanwhile`: in `save()`'s `onFailure`, when the failure's code is
   `menu_changed_meanwhile`, call `load()` and reopen the same entry from the new menu (same
   rule as `afterSave`'s reopen), then show the error text (`err_menu_changed_meanwhile`, already
   generated) in the form and as the error toast.
3. Allergens only when changed: `sendAllergens` already compares the draft with the stored
   allergens; also compare with the allergens as the form loaded them (Vue
   `saveAllergens(type, id, isNew)`: skip when not new and the draft equals the loaded value),
   so a form left untouched never writes allergens over a dashboard change. Same for the course
   (`sendCourse` compares already).
4. Remote change while editing: collect `entry.events()` in the ViewModel; on `PosEvent.Resync`
   (the engine's `menu-changed`): if the open form is dirty (any field differs from `formBase`,
   or a new entry, or the allergen / course draft differs) or a save runs, set
   `remoteNotice = true` and do nothing else; otherwise `load()` and reopen. Any newly opened or
   reopened form clears `remoteNotice`. The notice is a small amber row above the error line:
   text `menu_ed_remote_notice`, button `menu_ed_remote_reload` (min 48 dp) that clears the
   notice, `load()`s and reopens the entry (the edit is dropped). Test tags `menu_ed_remote`,
   `menu_ed_remote_reload`.
5. Event variant: the FFI keeps `EngineEvent::MenuChanged -> PosEvent::Resync { missed: 0 }`
   (`android/rust/pos-ffi/src/events.rs`). A real `PosEvent.MenuChanged(applied)` variant was
   not added in step 4 because every exhaustive `when` over `PosEvent` would need the SDK to
   check. If it is added later, the editor and the panel listen to it instead of `Resync`.

## 5. Tests and goldens

Unit (JVM) tests, next to the existing ones in `app/src/test/kotlin/.../feature/settings/`:
- `menusync/MenuSyncStateTest.kt`: `syncStateOf` for each case of section 2 (same cases as
  `ui/src/stores/catalogSync.test.ts`), the coded error (`|` replaced), the toast choice.
- `menusync/MenuSyncViewModelTest.kt` (fake gateway like `HubriseTestSupport.kt`): load at
  start; one call for two presses while running; status read again after success and after a
  refusal; `hubrise_unreachable` outcome -> error toast with the detail; Resync reloads.
- `menusync/MenuSyncSectionTest.kt` (Compose UI test): hidden when not configured or for a
  cashier; shown with online orders off; the five state texts; last sync in Brussels time
  (`2026-12-12 09:05:00` -> `12/12 10:05`); spinner and disabled button while running; the
  refused rows (`Maki saumon · Tableau de bord · TVA sur place → E · Refusée · vat_code: E`,
  and a nameless `Produit · pos-i13 · Caisse · prix → 12,50 · Une modification plus récente a
  gagné`); the held banner. Mirror `ui/e2e/menu-sync.spec.ts`.
- `HubriseSectionTest.aManagerExportsTheCatalogByHand` and the export cases of
  `HubriseViewModelTest`: delete; add one that the `catalog_export` tag is absent.
- `menu/MenuEditorViewModelTest.kt`: `base` sent as loaded for each kind and null for a new
  entry; `menu_changed_meanwhile` reloads and reopens with the error; Resync with a dirty form
  sets the notice and does not call `menuAdminGet`, with a clean form reloads; the reload button;
  a product saved with untouched allergens does not call `setAllergens`.
- `menu/MenuEditorContentTest.kt`: the notice row and its button.

Goldens (Roborazzi, `app/build.gradle.kts`): record a new golden for the settings third column
with the panel in state Ok and one in state Offline with two refused rows (fr and zh), and the
menu editor product form with the notice; re-record the online orders panel golden (export block
gone). Run the record task, review the images, commit them.

Then: `python3 scripts/android/check_ui_parity.py --strict` must list `catalog_sync_status` and
`sync_catalog_now` as CALLED; remove their two `pending:P5b-settings` lines from the
`ui-parity` block of `docs/android/PARITY.md` and update the CatalogSyncPanel row of
`docs/android/parity/settings.md` with the Kotlin files.
