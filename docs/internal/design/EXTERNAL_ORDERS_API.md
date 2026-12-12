# External orders through pili-api (contract v1, catalog sync v1.1)

Status: agreed with the pili-api thread, 2026-12-12. Owner decision (Bruno, 2026-12-11/12): HubRise
leaves the certified POS. pili-api (Go backend) talks to HubRise; the POS
keeps one small, stable entry point.

## What stays in the POS, what moves

Stays in the certified POS (fiscal rules, unchanged):

- An external order becomes a normal POS order and is signed by the FDM
  like any sale (SPF FAQ Q203). Prepaid: N at acceptance. Unpaid: P at
  acceptance, N at handover. A rejected order is never signed. A
  cancellation after N is a manager-confirmed refund N.
- Resolution against the LOCAL menu (every line must match an active
  product, VAT from the menu, totals must add up).
- The catalog is local and editable on the POS. The POS works 100 %
  offline; external orders simply stop arriving while it is offline.

Leaves the POS (moves to pili-api):

- HubRise OAuth, tokens, callbacks, catalog and inventory calls.
- Platform quirks (Deliveroo refs as names, channel names, own-driver
  detection, Just Eat Flyt bridge). pili-api sends clean orders.
- Catalog import from HubRise and the "menu managed by a source" lock.
- Echo of till sales to HubRise.

## Transport

- `pos.json`: `pili_api.url` is the whole base URL (pili-api serves it
  as `https://<host>/api/v1/pos/v1`), TLS only; the paths below follow it.
- `Authorization: Bearer <token>`: one token per POS installation. pili-api
  creates it (shown once, only its SHA-256 kept, revocable); one deployment
  is one restaurant, so the token names the location. The POS reads it
  from `pili_api.token_file`, never stores it in the database or a log.
- Errors: JSON `{"error":"<code>","message":"..."}`. 401 bad token (the
  POS stops and shows it), 404 unknown order, 409 cancelled upstream,
  422 `invalid_transition` (final, never retried), 413 catalog too large,
  429 with `Retry-After`. 5xx, 429 and network errors are retried with
  backoff.
- JSON, UTF-8. Money is always integer cents (`*_cents`). Times RFC 3339
  with offset.
- The POS is the client only. pili-api never calls the POS.

## 1. Pull orders

`GET /orders?after=<seq>&limit=50`

```json
{ "orders": [ExternalOrder], "next": 1234, "more": false, "server_time": "..." }
```

- Every order whose content or status changed after `seq` (new, modified,
  cancelled upstream), oldest first. `seq` is monotonic per location.
- The POS stores `next` after it has stored the page. Same order twice is
  handled once (keyed by `id`, newer `revision` wins).
- Called every 30 s while online, at start-up, and on demand.
- `after=0` on first start returns the orders still open (not completed,
  rejected or cancelled).

## 2. Push a status or a time

`PATCH /orders/{id}`

```json
{
  "status": "accepted",
  "confirmed_time": "2026-12-12T19:30:00+01:00",
  "reason": null,
  "pos_order_id": 812,
  "idempotency_key": "pili-pos-57"
}
```

- At least one of `status` and `confirmed_time` (staff can move the
  confirmed time alone after acceptance).
- `status`: `received`, `accepted`, `rejected`, `in_preparation`,
  `awaiting_collection`, `in_delivery`, `completed`.
- `reason` with `rejected`: the code of the reason staff picked,
  `out_of_stock`, `too_busy` or `closed` (stable codes, never shown as
  such: pili-api maps each one to the platform's own reason or text),
  or null when staff picked "other". At most 200 characters, so a code
  added later still fits.
- `idempotency_key` is `pili-pos-<outbox row id>`, the same on every
  retry: pili-api does it once.
- 200: done. 409: cancelled upstream, the POS parks the change and pulls
  again. 422: refused for good (parked with the reason).
- The webshop of pili-api itself follows the status the POS pushes
  (customer e-mails).
- A change the POS pushed does not need to come back in the feed. If it
  does, its `status` must already be the one the POS pushed (the POS
  stores the feed's status as it comes).

## 3. Export the catalog (manual)

`PUT /catalog`, sent only when staff press "Export catalog".

```json
{ "exported_at": "...", "pos_sw_version": "pili-pos-android/1.0.0",
  "catalog": { "categories": [...], "items": [...] } }
```

- `catalog` is the neutral `pos_catalog::Catalog` JSON
  (`crates/pos-catalog/src/model.rs`): categories, items (`key`,
  `category_key`, `kind`, `names`, `price_cents`, `vat_eat_in`,
  `vat_takeaway`, `available`, `groups` with `options`, `allergens`).
- `key` of an item, group and option are the POS's stable keys. Orders
  must come back with these keys: `item_key` = `Item.key`, `option_key` =
  the full `Choice.key`, a charge's `item_key` = the charge item's key
  (`charge:<ref>`). Rows made on the POS get `pos-c<id>`, `pos-i<id>`,
  `charge:pos-i<id>`, `pos-g<id>`, `pos-g<group>|pos-o<id>` at their first
  export, never changed afterwards.
- Exported: every active category and product, `on_pos: false` products
  (sold online only) and charges (`kind: "charge"`) included; while
  online orders are switched on, a sold-out product or an option off sale
  has `available: false` (switched off: everything is `available: true`). pili-api filters
  what it publishes. `code` (the menu code) is kept. The gift voucher
  system product never leaves the POS.
- A key that disappears from a later export comes back in orders as
  `item_key: null`.
- 202 `{"catalog_version":"...", "issues":[{"key":"...","message":"..."}]}`.

## 4. Push sold-out

`PUT /inventory`, one product per request, sent by the same worker as the
statuses when a cashier sets or clears "Épuisé" (only for a product that
has a key, that is, one that was exported or came with a key).

```json
{ "items": [{ "key": "pos-i12", "available": false, "until": "2026-12-13T04:00:00+01:00" }] }
```

- `available: false` with `until`: sold out for the business day (the
  end of the day the Z closes). Without `until`: sold out until a
  cashier puts it back. `available: true`: on sale again.
- The body is the product's state at send time: several changes made
  offline end as one request.
- 2xx done; 400, 403, 404, 413, 422 parked with the reason; 401 marks the
  token; anything else retried with backoff.

## ExternalOrder v1

```json
{
  "id": "ord_9f2",            "seq": 1234,          "revision": 3,
  "hubrise_id": "3qr2nm3",
  "source": "deliveroo",      "source_ref": "#4821", "collection_code": "4821",
  "status": "new",
  "service_type": "delivery", "delivered_by": "platform",
  "created_at": "...", "expected_time": "...", "asap": true, "confirmed_time": null,
  "customer_notes": "no wasabi",
  "customer": { "name": "Anna D.", "phone": "+32...", "phone_access_code": "123 45",
                "address_1": "...", "address_2": "...", "postal_code": "4000",
                "city": "Liège", "delivery_notes": "door code 12" },
  "driver_pickup_url": null,
  "items": [{
    "line_id": "l1", "item_key": "p-12", "name": "Maki saumon",
    "quantity": "2", "unit_price_cents": 650, "notes": null,
    "options": [{ "group_key": "g-3", "option_key": "o-7", "name": "Sésame",
                  "price_cents": 0, "quantity": 1, "removed": false }]
  }],
  "discounts": [{ "name": "-10 %", "ref": "promo10", "amount_cents": 130 }],
  "charges": [{ "name": "Delivery", "item_key": "c-delivery", "kind": "delivery",
                "amount_cents": 250, "kept_by_restaurant": true }],
  "payments": [{ "method": "online", "name": "Deliveroo", "amount_cents": 1420 }],
  "total_cents": 1420
}
```

- `source`: `takeaway_com`, `deliveroo`, `uber_eats`, `webshop` (the
  pili-api webshop: `online` for Mollie, `cash` for pay at pickup), `other`.
- `status` (pili-api's view): `new`, `received`, `accepted`,
  `in_preparation`, `awaiting_collection`, `in_delivery`, `completed`,
  `rejected`, `cancelled`.
- `delivered_by`: `platform` or `restaurant` (pili-api decides it).
- `item_key` / `option_key`: POS catalog keys from the last export.
  `null` when pili-api could not match: the POS shows the line for
  review and refuses to accept until it is fixed.
- `quantity`: decimal string (a JSON number is read too), usually an
  integer. `unit_price_cents` is per unit WITHOUT the options; an
  option's `price_cents` is per option unit. The line is
  (`unit_price_cents` + sum of option `price_cents` x option `quantity`)
  x `quantity`; `total_cents` = lines - discounts + charges.
- `hubrise_id`: the order hub's id of the order, when it came through
  the hub. The POS may already hold the order under that id (from before
  the switch to pili-api): it is then the same order, never a second one.
- One order the POS cannot read or store is set aside with its reason
  (`pili_api_failed_orders`); the cursor moves on.
- `payments.method`: `online` (prepaid), `cash`, `card` (paid at
  handover).
- `kept_by_restaurant`: true for the restaurant's own delivery fee
  (signed, follows the food's VAT); false for a platform fee (not
  signed).

## 5. Two-way catalog sync (v1.1)

Status: agreed in principle with the pili-api thread, 2026-12-12 (its
answer: `/mnt/project-files/pili-api/catalog-sync-v1.1-pili-api-answer.md`).
Owner decision (Bruno, 2026-12-12): the menu is edited on the POS (also
offline) and in the dashboard, each side gets the other's changes. This
replaces "nothing from outside overwrites the menu" of v1. Additive: the
v1 endpoints are unchanged.

A change is one field of one entity:

```json
{ "change_id": "<uuid made by the origin>", "origin": "pos",
  "author": "Marie", "entity": "item", "key": "pos-i12",
  "field": "price_cents", "value": 1250,
  "changed_at": "2026-12-12T18:01:02+01:00" }
```

- `origin`: `pos` or `dashboard`. `entity`: `category`, `item`, `group`,
  `option`. `key`: the stable keys of section 3; a dashboard creation gets
  `d-<uuid>`.
- Fields: `names.<lang>`, `price_cents`, `vat_eat_in`, `vat_takeaway`,
  `category_key`, `sort_order`, `active`, `on_pos`, `code`, `allergens`,
  `kitchen`, `open_price`, `sold_by_weight`; groups `min`, `max`; options
  `price_cents`. `_create` carries the whole entity (neutral `pos_catalog`
  shape). There is never a delete: `active: false`.
- VAT is the POS letter (`A` 21 %, `B` 12 %, `C` 6 %, `D` 0 %, `X` out of
  scope), stored and edited as such on both sides, no category mapping.
  Anything else is `invalid`.
- Webshop-only fields (images, descriptions, flags, web visibility) are
  never in the feed. A POS creation is hidden on the webshop until the
  owner shows it in the dashboard.
- Sold-out stays on `PUT /inventory` (section 4).

`POST /catalog/changes` `{"changes": [...]}`, at most 200, applied in
order, each one on its own, idempotent by `change_id`:
`200 {"results": [{"change_id", "version", "outcome", "message"?}]}`,
same order; `outcome` is `applied`, `superseded` (a later change of the
same field already won) or `invalid` (final, with a message). The POS
sends from a local outbox, so edits made offline wait there.

`GET /catalog/changes?after=<version>&limit=200`
`{"changes": [{..., "version", "changed_at", "origin_changed_at"}], "next", "more"}`:
`version` is pili-api's monotonic sequence per location. The feed holds
the POS's own changes too (the POS skips them by `change_id`). Polled
with the orders (every 30 s, at start, on "Actualiser").

Conflict rule, the same on both sides so they converge: last write wins
PER FIELD by `changed_at`; on a tie the dashboard wins. pili-api clamps a
`changed_at` more than 2 minutes in the future to its receive time; the
feed's `changed_at` is the effective one and the POS compares with it.
The POS applies a feed change only if that `changed_at` is not older
than the field's last local change. pili-api keeps the losing changes for
a later conflict screen in the back office.

Baseline: `PUT /catalog` and `GET /catalog` return `changes_version`, the
starting cursor (`catalog_version` stays the content id). First sync with
no catalog on pili-api: the POS sends it whole (`PUT /catalog`). pili-api
already has one: the POS reads `GET /catalog` (`{catalog_version,
changes_version, catalog}`) and applies it with the same rule. A
`PUT /catalog` onto an existing catalog is turned by pili-api into
per-field changes stamped with `exported_at`, so a late export never
overwrites a newer dashboard edit (response: `applied` / `superseded`
counts).

Precisions (POS step 2, 2026-12-12; the mock `crates/pos-pili-api-mock`
follows them):

- No catalog yet: `GET /catalog` answers 404 `{"error": "no_catalog"}`
  (any other 404 is an older server: the POS retries later). Any 200 is
  "pili-api has a catalog".
- `PUT /catalog` always answers `changes_version`. `applied` and
  `superseded` are present only when pili-api already had a catalog and
  turned this one into changes; their absence means this catalog was the
  first one, the baseline.
- `_create` value: the neutral shape plus `sort_order`, `active`, and the
  parent's key (`item_key` of a group, `group_key` of an option).
  Category fields: `names.<lang>`, `sort_order`, `active`; group:
  `names.<lang>`, `min`, `max` (null: no maximum, which the POS refuses, see below), `sort_order`,
  `active`; option: `names.<lang>`, `price_cents`, `sort_order`,
  `active`, `allergens`. `names.<lang>: null` removes that language.
  `allergens` is null ("no information") or `{contains, may_contain}`.
  `vat_takeaway` is the label that applies (the eat-in one when the
  product has no own takeaway label).
- `changed_at` is Brussels time with its offset, to the millisecond;
  compare instants, not strings.
- `version` of a result is the feed version of an `applied` change, null
  for `superseded` and `invalid`. More than 200 changes: 413
  `too_many_changes`; a body without `changes`: 400 `invalid_request`.
  Only a change's own answer makes it `invalid`: on a 400 or 422 for a
  batch the POS sends its changes again one at a time, and a 400 or 422
  for a request that carried one change alone is that change's refusal.
  413, 5xx, 429 and a network error hold the queue (same `change_id`s
  later, with backoff).
- A key pili-api does not know (never in a catalog it accepted, never
  created by an applied `_create`) makes a change `invalid`, and so does a
  `_create` whose parent it does not know. The POS keeps which keys
  pili-api knows (`catalog_known_keys`: the keys of an acknowledged
  `PUT /catalog`, the entity of an applied or superseded `_create` with
  the groups and options nested in it) and sends the first change of an
  unknown key as a `_create` of the whole entity as it is then, its
  parent's `_create` first when the parent is unknown too (rows the
  baseline left out: inactive rows, products of an inactive category,
  inactive groups and options). The `PUT /catalog` content stays active
  rows only.
- An applied `_create` stamps its `changed_at` on every field of the
  entity it carries. On the POS each change of a field is at least 1 ms
  after the field's last change (`max(now, last + 1 ms)`), so a clock set
  back never reorders a field's changes.
- A group never moves to another product, nor an option to another group
  (their keys belong to their parent): the menu editor refuses it
  (`menu_parent_fixed`). A product may change category (`category_key`;
  an unknown category goes first as a `_create`).
- Sold-out never travels with the sync: a `_create` always carries
  `available: true`. The whole catalog (baseline and manual export)
  carries the sold-out state (`available: false`) only while online
  orders are switched on; otherwise every product is `available: true`.
- `catalog_version` is the content hash of the catalog: hex SHA-256 of
  its neutral JSON as the POS serialises it (`pos_catalog::hash`, the
  bytes of the `catalog` member of the POS's `PUT`). `exported_at` is the
  instant the POS read the menu it sends. Before the baseline is done the
  POS keeps the catalog it is about to send; if the answer is lost and
  `GET /catalog` then answers a `catalog_version` equal to that hash (or
  serves a catalog that hashes the same), the baseline is done with it.
  A `PUT` answered with counts also completes the baseline when its
  `catalog_version` is the hash of the catalog sent (pili-api now holds
  exactly it), so a manual export can complete it. To confirm by
  pili-api: its `catalog_version` is this hash.
- The worker's baseline and a manual export never run at the same time,
  so their answers are recorded in the order they were sent.
- The POS pushes, and a manager may export, whenever `pili_api` is
  configured, online orders switched on or not. The online orders switch
  governs only the orders, their statuses and the sold-out
  (`PUT /inventory`).

Precisions (POS step 3, the pull, 2026-12-12; the mock follows them):

- The POS pulls in the same catalog pass as the push, after it, every
  30 s and on "Actualiser" (also with online orders switched off: only
  the order part is then refused). Pages of 200 until `more` is false;
  `next` is stored once the whole page is in, each change being journalled
  with its local verdict in its own transaction, so a page read again
  (after a crash) changes nothing: a `change_id` already in the journal
  (the POS's own, or pulled before) is skipped. A feed failure is
  recorded and retried at the next pass, without holding the push.
- A change applies only if its `changed_at` is not older than the
  field's last change on the POS; on a tie the dashboard wins. A losing
  change is kept (`superseded`), not applied.
- The POS applies through its menu editor's rules (names with the
  establishment's language, 60 characters; prices 0 to 999 999 cents; VAT
  `A`/`B`/`C`/`D`/`X`; `sort_order` 0 to 99 999; a code of 12 characters
  no other active product holds; never `open_price` with
  `sold_by_weight`; a group `max` of at least 1, `min` not above it). What it refuses (a bad value, an unknown key, an unknown field,
  the POS's own `pili:` rows, a group or option moved to another parent)
  is kept as `invalid` with the reason, never applied, and never stops
  the feed: pili-api and the POS then differ on that field until one of
  them changes it again.
- A `_create` whose parent the POS does not have yet, and a change of an
  entity whose `_create` waits, are held and tried again on every pass.
  A `_create` of a key the POS already has is `superseded` (nothing
  written). A product created in the dashboard is sold online only on
  the POS (`on_pos: false` unless the value says otherwise).
- When the dine-in label changes on a product without a takeaway label
  of its own, the POS keeps the old label as its takeaway label, so
  `vat_takeaway` stays the value pili-api holds.
- The snapshot (`pending_pull`: pili-api already had a catalog at the
  first sync). The POS reads `GET /catalog` (its keys are then known to
  pili-api), pushes its pending changes first (pili-api judges each one,
  last write wins), reads `GET /catalog` again when something went out,
  and merges it: field by field pili-api's value is the truth, unless the
  POS changed the field itself (a clock of origin `pos`; a clock a pulled
  change set does not count) later than pili-api's instant for it
  (`clocks`, proposal D below; a tie goes to pili-api), or, without an
  instant, with a change that has not gone out yet. A local value that
  wins is pushed at the instant of the local edit (its clock), never
  "now". A language the snapshot does not name is left alone; an entity
  only pili-api holds is created on the POS; an active POS row pili-api
  does not hold is pushed as a `_create`, parents first. One short
  transaction per entity, the baseline flip last; the merge's changes
  have ids made of the snapshot's `changes_version`, entity, key and
  field, so a merge resumed after a crash does nothing twice. Then the
  cursor is the snapshot's `changes_version` and the baseline is done. A
  whole `PUT /catalog` never goes onto a catalog pili-api already holds.
- Held changes: a held change is settled `invalid` when the `_create` of
  the parent it waits for was journalled `invalid` (it can never come),
  or after 50 tries. The status panel reads `held`, `rejected` and
  `pull_error` (`catalog_pull::health`).
- The menu editor sends the entry as its form loaded it (`base`); the
  engine writes and journals only the fields the form changed from it,
  and refuses `menu_changed_meanwhile` when a field the form changed also
  changed since (a dashboard edit pulled meanwhile). Without `base` (an
  older client) the form is written whole.
- Events: the UIs get `menu-changed` once per pass, only when a pulled
  change wrote something (a change that finds its value already there
  counts apart), also when the pass then fails.

Proposed to pili-api (POS step 3 review, 2026-12-12; the mock follows
them):

- A. A `superseded` or `invalid` result of a field pili-api holds carries
  `"current": {"value", "changed_at"}`: the field's winning value and the
  instant of its change. The POS applies it like a pulled change (last
  write wins against its clock, id `current:<change_id>`); for an
  `invalid` one, whose value never counted, the field's clock takes the
  winner's instant first while it is still that change's.
- B. When the feed brings back one of the POS's own changes, the POS
  replaces the instant of every clock that change still holds
  (`catalog_field_clock.change_id`) with the feed's effective, clamped
  `changed_at`, so a dashboard edit made after a clamped POS change wins
  on both sides.
- C. Once the baseline is done, the manual export ("Exporter le
  catalogue") runs a sync pass (push, then pull) instead of `PUT
  /catalog`, and an answer to a `PUT` never moves the cursor once the
  baseline is done: the pull owns it, so no dashboard change is skipped.
- D. `GET /catalog` carries `"clocks": {"<entity>:<key>:<field>":
  changed_at}`, the instant of each field's last change; the snapshot
  merge compares real instants when it is there.
- Applying, the POS also refuses a `_create` flag that is present but
  not a boolean (`active`, `visible`, `on_pos`, `kitchen`, `open_price`,
  `sold_by_weight`), a `kind` other than `product` or `charge`, a group
  `max` of null (the menu editor has no "no maximum": a group needs a
  maximum of at least 1), and a product put back on sale whose code an
  active product already holds.

On the POS: every applied remote change is written in the append-only
`menu_change_log` (`changed_by` = `pili-api:<author>`), like a manager's
edit in the menu editor. Order lines keep their own name, price and VAT,
so an open order or a signed ticket never changes (AM art. 44).

## pili-api's precisions (its `docs/poslink/README.md`, 2026-12-12)

- 400 `invalid_request` (malformed body, reason over 200 characters, a
  NUL character, inventory `until` with `available: true` or more than
  5 minutes in the past) and 422 `idempotency_conflict` (a key reused
  for another body or order) are final: the POS parks the row.
- `after=0` ignores `limit`: every open order in one page, `next` = the
  head, `more` = false. A cursor beyond the head (database restored) is
  answered like `after=0`; the POS matches orders by id, so nothing is
  taken twice.
- An upstream cancellation can come for an order the POS already
  completed (the sale waits for a manager's refund) or rejected
  (nothing is signed).
- `in_delivery` only for `service_type` delivery: the POS refuses it
  locally for other orders (`hubrise_status_not_allowed`).
- A repeated `rejected` with another reason is a no-op.
- The `source` enum is stable (a database check on pili-api's side).

## Not in v1

Order modifications after acceptance, opening hours, final delivery time
pushed by the platform: pili-api handles these with HubRise; if the POS
needs them later they come as new fields (additive change only).
