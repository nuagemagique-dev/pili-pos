# External orders through pili-api (contract v1, catalog sync v1.1, pili-api step 6b)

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
  A plain `http://` URL to another host than the loopback (127.0.0.1,
  localhost, [::1], 10.0.2.2: the mock of the tests and the end to end)
  gives no client: no request is sent and the pull records the problem.
  The POS never follows a redirect (a 3xx is an error), so the token only
  goes to the configured URL.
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
- Called every 10 s while online (every 30 s before 2026-12-26), at start-up, and on demand.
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
- (Addition, 2026-12-26) `status` may also be `cancelled`: the restaurant
  cancels an order it had accepted (from `accepted`, `in_preparation`,
  `awaiting_collection` or `in_delivery`), only when the order says
  `can_cancel: true`; otherwise 422 `invalid_transition`. An order
  already cancelled answers 200. `reason` takes the codes of `rejected`
  and `customer_request`. pili-api cancels the order at its source: a
  webshop order paid online is refunded to the customer, Uber Eats gets
  the cancellation. The refund N (or the closing of the P) is the POS's.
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

`PUT /catalog`, sent by the first sync (section 5) and, before the
catalog sync, when staff pressed "Export catalog".

```json
{ "exported_at": "...", "pos_sw_version": "pili-pos-android/1.0.0",
  "export_id": "...", "publish": false,
  "catalog": { "categories": [...], "items": [...] } }
```

- `exported_at` is the instant the POS read its menu for this body (the
  snapshot instant, step 6b Q2): pili-api stamps the POS's values of the
  first sync at it.
- `publish`: after the first sync every `PUT /catalog` without
  `"publish": false` asks pili-api to publish the merged catalog to the
  platforms; the POS always sends `false` (it publishes with
  `POST /catalog/publish`, section 5), and the export that makes the first
  sync never publishes.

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
- 202 `{"catalog_version":"...", "issues":[{"key":"...","message":"..."}], ...}`;
  with the catalog sync the body also carries `export_id` and the answer
  `export_id`, `catalog_sha256`, `changes_version`, `mode` and
  `baseline_export_id` (section 5). After the first sync an export is
  only stored by pili-api (it overrides nothing: order changes go through
  `POST /catalog/changes`), and the POS's manual export runs a sync pass
  instead, then asks for a publish (section 5).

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

### GET /inventory (step 6b)

`{"items": [...], "options": [...], "server_time": "..."}`, each entry
`{key, available, until, origin, updated_at}` with `origin` `pos` or
`dashboard`. The POS reads it in each menu sync pass, after the pull,
only while online orders are switched on (the same switch as the push
above: switched off, the POS neither sends nor takes sold-out), and
applies the entries of origin `dashboard` to its own sold-out tables
(`menu_item_sold_out`, the append-only `sold_out_log` with author
`pili-api:dashboard`):

- An entry of the POS's own origin, a key the POS lacks, the gift
  voucher rows (`pili:`) and the system category are skipped.
- A product whose local sold-out change has not gone out yet (a queued
  `PUT /inventory`) keeps the local state; otherwise the dashboard's entry
  applies only when its `updated_at` is later than the product's last
  local set or clear (both on pili-api's clock: the POS corrects its own
  times by `server_time` minus its clock).
- A dashboard sold-out whose `until` is not later than pili-api's time
  (`server_time`, the POS clock moved by the same skew) is not taken; with
  a future `until` it is the business-day sold-out, else until put back.
- What it applies is never queued for `PUT /inventory`: no echo.
- `options` are ignored: the POS has no sold-out for an option.
- A pass that took a sold-out emits `menu-changed` with `applied` 0 and
  `soldOut` the count: the till grid refreshes its sold-out marks, but the
  open menu editor shows no notice and the online orders waiting for
  review are not resolved again (no product changed).
- A 404 or 405 (an older pili-api) is ignored; another failure is
  logged and tried again next pass, it never holds the sync.

## ExternalOrder v1

```json
{
  "id": "ord_9f2",            "seq": 1234,          "revision": 3,
  "hubrise_id": "3qr2nm3",
  "source": "deliveroo",      "source_ref": "#4821", "collection_code": "4821",
  "status": "new",
  "service_type": "delivery", "delivered_by": "platform",
  "created_at": "...", "expected_time": "...", "asap": true, "confirmed_time": null,
  "can_cancel": false,
  "customer_notes": "no wasabi",
  "customer_comment": null,    "extras": [],          "cash_tendered_cents": null,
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
- (Addition, 2026-12-26) `can_cancel`: whether the POS may cancel the
  order after its acceptance (section 2). True for `webshop` and
  `uber_eats`; false for `deliveroo`, `takeaway_com` and `other`, where
  staff call the platform. Absent (an older pili-api) means false.
- `customer_notes`: everything the customer said, in one text. For a
  webshop order it also holds the extras and the change to prepare, in
  English, for a POS that does not read the three fields below.
- (Addition, 2026-12-26) `customer_comment` is the comment alone,
  `extras` what the customer asked for with the order
  (`[{"name": "sauce", "options": ["sweet"]}]`), `cash_tendered_cents`
  the amount a cash customer pays with. Only the webshop fills them.
  A POS that reads them shows `customer_comment` in place of
  `customer_notes` as soon as `extras` or `cash_tendered_cents` is set,
  and `customer_notes` otherwise.
- `customer.phone` and `customer.phone_access_code`: for a platform order
  both belong to the platform's customer support (the code is what the
  restaurant gives when it calls that number), not to the customer.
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
  the switch to pili-api): it is then the same order, never a second one,
  and the status changes queued under the hub id and not sent yet go to
  the pili-api id. The POS keeps the `hubrise_id` with the order: the same
  hub order under a second pili-api id is set aside
  (`pili_api_failed_orders`), never stored or signed twice.
- One order the POS cannot read, or refuses as it is, is set aside with
  its reason (`pili_api_failed_orders`); the cursor moves on. A local
  fault (the database) rolls the whole page back: the cursor stays and
  the page is read again on the next pass.
- `payments.method`: `online` (prepaid), `cash`, `card` (paid at
  handover).
- `kept_by_restaurant`: true for the restaurant's own delivery fee
  (signed, follows the food's VAT); false for a platform fee (not
  signed).

## 5. Two-way catalog sync (v1.1)

Reference: pili-api's own wire contract, "Two-way catalog sync: wire
contract (v1)" (copy: `/mnt/project-files/pili-api/catalog-sync-contract.md`;
its design in pili-api's `DESIGN.md` beside it). That file wins over this
section; this section says what the POS does with it. Owner decision
(Bruno, 2026-12-12): the menu is edited on the POS (also offline) and in
the dashboard, each side gets the other's changes. This replaces "nothing
from outside overwrites the menu" of v1. Additive: the v1 endpoints are
unchanged, `PUT /catalog` gains `export_id` and a new answer (below).

### Changes

A change is one field of one entity, `change_id` (a UUID the origin makes)
being its idempotency key:

```json
{ "change_id": "9b1f0f7e-3c1a-4c55-9d8e-2a53a1e0c6b1", "origin": "pos",
  "author": "Marie", "entity": "item", "key": "pos-i12",
  "field": "price_cents", "value": 1250,
  "changed_at": "2026-12-12T18:01:02.000+01:00" }
```

- `origin`: `pos` (may be left out) or `dashboard`; pili-api refuses any
  other origin from the POS. `entity`: `category`, `item`, `group`,
  `option`. `key`: the stable keys of section 3; a dashboard creation gets
  `d-<uuid>` (the POS never makes one up). `author`: at most 100
  characters.
- Fields and pili-api's ranges: `names.fr|en|nl|zh` (200 characters,
  `""` or null removes the language, never `names.fr`), `sort_order`
  (-1 000 000 to 1 000 000), `active` (there is never a delete), items
  `price_cents` (0 to 10 000 000), `vat_eat_in`, `vat_takeaway`,
  `category_key`, `code` (null or 40 characters), `on_pos`, `kitchen`,
  `open_price`, `sold_by_weight`, items and options `allergens` (null =
  no information, or `{contains, may_contain}` with the 14 POS codes),
  groups `min` (0 to 99) and `max` (null = no maximum, or 1 to 99), options
  `price_cents`, and `_create`.
- VAT is the POS letter (`A` 21 %, `B` 12 %, `C` 6 %, `D` 0 %, `X` out of
  scope), per product, on both sides, no category mapping. Usual pairs
  today: food B/C (12 % eaten in, 6 % taken away or delivered: the 12 %
  takeaway measure announced for 1 March 2026 is suspended), alcohol A/A,
  soft drinks A/C.
- `_create`: the entity in the neutral `pos_catalog` shape plus
  `sort_order`, `active` and the parent's key (`category_key`, `item_key`
  of a group, `group_key` of an option). An item comes WITHOUT its groups
  and a group without its options: each child is its own `_create`, parents
  first (pili-api refuses nested children as `invalid`). Absent members
  take the POS defaults (`kind` product, `kitchen`, `on_pos`, `active`,
  `visible` true, `sort_order` 0, `min` 0, `max` null, `allergens` null,
  an option's price 0); an item's `price_cents`, both VAT letters and a
  French name are required. A `_create` from pili-api (feed or `current`)
  always carries `available: true`: sold-out never travels with the sync,
  it stays on `PUT /inventory` (section 4).
- Parents are fixed: a group never moves to another item, nor an option
  to another group (the menu editor refuses it, `menu_parent_fixed`). An
  item may change category.
- Webshop-only fields (images, descriptions, flags, web visibility) never
  enter the feed. A POS creation starts hidden on the webshop.
- Last write wins per field by the effective `changed_at`; on a tie the
  dashboard wins, between two changes of the same origin the greater
  `change_id` (text order). pili-api clamps a `changed_at` more than
  2 minutes after its receive time to that time; times are RFC 3339,
  truncated to microseconds. A dashboard edit is stamped now, or 1 µs after
  the field's clock when that clock is ahead. The POS stores the effective
  `changed_at` as the field's clock: the one of an `applied` result, and
  the feed's when its own change comes back.

### POST /catalog/changes

`{"changes": [...]}`, 1 to 200, applied each on its own and in order.
More than 200: 413 `too_many_changes`, nothing applied. No changes, a
change without `change_id` or `changed_at`, or a NUL character: 400
`invalid_request` for the whole batch. 200 `{"results": [...]}`, one per
change, in order:

- `applied`: `version` (its place in the feed) and the effective
  `changed_at`, which the POS takes as the field's clock.
- `superseded`: `version` null, `superseded_by` (the winner's
  `change_id`, absent for a `_create` of an entity the first sync linked
  that nothing touched since) and `current`.
- `held`, `reason` `manual_link` (step 6b Q1): the key waits for a
  manual link in the dashboard (an ambiguous match of the first sync).
  Not stored by pili-api: the same `change_id` is judged again when sent
  again.
- `invalid`: final, `message`, and `current` when the entity and the field
  exist (an unknown key, an unknown parent, nested children, a bad type
  or range, `min` above `max`).
- `current` = `{"value", "changed_at"?, "clocks"?}`: the value pili-api holds and the
  effective instant of its last change (`changed_at` absent when the field
  has no clock: a language the entity lacks, `value` `""`). The POS
  applies it like a pulled change (id `current:<change_id>`, last write
  wins against its clock; for an `invalid` change, which never counted,
  the field's clock first becomes the winner's own, its instant, origin
  and id, while it is still that change's, so `current` always applies
  and never loses the same-origin tie-break to the refused change's id;
  without an instant, only while the clock is still the refused
  change's).
- A `_create` of a key pili-api already has is `superseded` with
  `current.value` = the entity in `_create` shape (no children) and
  `current.clocks` = `{field: changed_at}` per field, `changed_at` being
  the newest of them (step 6b Q4). The POS judges each field against its
  own clock (the entity's `changed_at` only for a field `clocks` does not
  name, or an older pili-api without `clocks`). The POS then takes
  pili-api's fields, except a local edit the `_create` carried,
  which it sends again as an ordinary change at the instant of the edit
  (pili-api judges it).
- Replays (same `change_id`, origin, entity, key, field, `changed_at`,
  value as JSON) get the stored result again; the same `change_id` with
  other content is `invalid` ("change_id already used for another
  change").

The POS sends from a local outbox (journal `catalog_changes`), oldest
first, so edits made offline wait there. A 413 `too_many_changes` on a
batch of more than one change halves the batch for the rest of the pass,
down to one change. A 413 on one change, 5xx, 429 and a network error
hold the queue (same `change_id`s later, backoff 30 s doubling, at most
30 min). A 400 or 422 for a batch sends its changes again one at a time;
only a change's own answer (its result, or the refusal of a request that
carried it alone) makes it `invalid`.

A `held` result keeps the change pending, set aside (`held_reason`,
`held_entity`, `held_key` on `catalog_change_state`, migration 100) while
the rest of the queue goes on; it is not counted in `pending` but in
`waiting_link`. The key waiting is kept in `catalog_pending_keys`, which
the `pending_keys: [{entity, key, reason}]` list of the baseline answer
and of `GET /catalog` replaces each time it is read. A change of a key in
that list, or of a child of one (a group or option of a waiting item, an
option of a waiting group, the children of a waiting `_create`, a product
moved into a waiting category), is held locally without being sent. So is
a change that needs an entity made on the POS whose `_create` is held: the
entity's later field changes, the `_create`s of its groups and of their
options, held for the key the `_create` waits for (pili-api does not know
the entity until its `_create` goes through, and would answer them
`invalid` for good). A change goes in a later batch than the `_create` of
an entity it needs (a field of it, a child, a product moving into it), so
a `_create` answered `held` for a key the list did not name holds its
children before they are sent; should a child still come back `invalid`
in the batch whose earlier `held` answer held its parent, it is held with
the parent, not refused. A key
is released, and its held changes go again as they are (same
`change_id`s), when it shows up in the feed, when a change of it is
`applied` or `superseded`, or when a refreshed list no longer names it.
While changes are held the worker reads `GET /catalog` again for the list
every 15 minutes, and a manager's "Synchroniser le menu" always does; once
the first sync is done it also reads it once when it never did (a
database whose first sync was made before migration 100), held changes or
not; an
older pili-api without the list releases every held change, and pili-api
holds again those still waiting. The `retry_at` column (migration 99) of
the earlier "manual link" message heuristic is no longer used. A change
of a key pili-api does not know (`catalog_known_keys`: the keys of the baseline and of applied or
superseded `_create`s; rows the baseline left out: inactive rows, products
of an inactive category, inactive groups and options) goes as a `_create`
of the whole entity as it is then, parents first, then one `_create` per
active child. On the POS each change of a field is at least 1 ms after the
field's last change (`max(now, last + 1 ms)`); the POS sends Brussels time
with its offset, to the millisecond.

### GET /catalog/changes?after=N&limit=N

The feed of applied changes from both origins, oldest first, gap-free
versions. `limit` defaults to 200, at most 500; the POS asks 200.
`{"changes": [{version, change_id, origin, author, entity, key, field,
value, changed_at, origin_changed_at}], "next", "more"}`: `changed_at` is
the effective one, `origin_changed_at` the one sent; `next` is the last
version returned (`after` on an empty page). The feed holds the
dashboard's changes, the POS's own and the first sync's.

`{"changes": [], "next": <head>, "more": false, "reset": true}`: `after`
is beyond the head (pili-api restored from a backup). The POS merges
`GET /catalog` again (the snapshot rule below), pushes what is newer
locally and continues from the snapshot's `changes_version`. Each reset
counts one more `reset_epoch` (migration 99). The keys pili-api knows
(`catalog_known_keys`) are rebuilt from the snapshot before the push and
the merge, so a local row made after the backup is pushed as a
`_create` again.

The merge after a reset (step 6b Q5, `catalog_sync_cursor.restoring`
while it runs) differs from the first one: every local field whose clock
is newer than the restored one, or that the snapshot gives no clock for,
is pushed back, whoever wrote it, as a new change (new `change_id`) at the
field's own `changed_at`; a value the dashboard wrote (the clock's origin
is `dashboard`) goes with the author `restore:dashboard`, a POS value
with the author of the POS change that set it. An entity the POS holds
and the restored catalog lacks goes back as `_create`s, a `d-` entity
with its `d-` key and the author `restore:dashboard`. A field the POS has
no clock for takes the restored value.

The POS pulls in the same pass as the push, after it, every 30 s and on
"Actualiser" (also with online orders switched off). Pages until `more` is
false; `next` is stored once the whole page is in, each change journalled
with its local verdict in its own transaction, so a page read again
changes nothing (a `change_id` already in the journal is skipped). A feed
failure is recorded and retried next pass without holding the push.

- A change applies only if its `changed_at` is not older than the field's
  clock, with the tie rules above. A losing change is kept `superseded`;
  when its value is the one the POS already has, its message is "same
  value" (counted as `remote_same`, no conflict, left out of the status
  panel's list: the first sync replays the POS's own values). When one of the POS's own changes comes back, every clock it
  still holds takes the feed's `changed_at`.
- The POS applies through its menu editor's rules, which are narrower than
  pili-api's ranges (names in the establishment's language, 60
  characters; prices 0 to 999 999 cents; `sort_order` 0 to 99 999; a code
  of 12 characters no other active product holds; never `open_price` with
  `sold_by_weight`; a group `max` of at least 1, never null, `min` not
  above it; `_create` flags booleans, `kind` product or charge; a product
  put back on sale whose code an active product holds is refused). What it
  refuses (also an unknown key or field, the POS's own `pili:` rows, a
  moved group or option) is journalled `invalid` with the reason, never
  applied, and never stops the feed: the two sides then differ on that
  field until one of them changes it again.
- A `_create` whose parent the POS lacks, and a change of an entity whose
  `_create` waits, are held and tried again each pass; a held change is
  settled `invalid` when its parent's `_create` was `invalid`, or after 50
  tries. A `_create` of a key the POS has writes the fields it carries
  that differ (a field of its own each, id `<change_id>#<field>`, same
  rule). A dashboard product is sold online only on the POS (`on_pos`
  false unless the value says otherwise).
- When the dine-in label changes on a product without a takeaway label of
  its own, the POS keeps the old label as its takeaway label, so
  `vat_takeaway` stays the value pili-api holds.
- Every applied remote change is written in the append-only
  `menu_change_log` (`changed_by` = `pili-api:<author>`). Order lines keep
  their own name, price and VAT, so an open order or a signed ticket never
  changes (AM art. 44). The UIs get `menu-changed` once per pass, only when
  a pulled change wrote something (`applied`, the count; a dashboard
  sold-out alone comes as `applied` 0, `soldOut` its count, section 4).
- The menu editor sends the entry as its form loaded it (`base`); the
  engine journals only the fields the form changed and refuses
  `menu_changed_meanwhile` when one of them changed since.

### GET /catalog

`{catalog_version, changes_version, baseline_export_id, catalog, clocks}`
read in one snapshot; 404 `{"error": "no_catalog"}` before the first sync
(any other 404 is an older server: the POS retries later).

- `catalog`: the `pos_catalog` shape plus `sort_order` and `active` on
  every entity, `item_key` on groups and `group_key` on options; retired
  entities are listed with `active: false`; `code` is absent when there is
  none, `sold_by_weight` when false; `available` is `active`.
- `catalog_version` is pili-api's canonical content hash, NOT a hash of
  the POS's bytes: the POS never compares it with anything.
- `changes_version`: the feed head the snapshot reflects; the pull
  continues after it.
- `baseline_export_id`: the `export_id` of the export that made the first
  sync.
- `clocks`: `{"<entity>:<key>:<field>": changed_at}`, the effective
  instant of every field that has one.

The snapshot merge (`pending_pull`, or a feed `reset`): field by field
pili-api's value is the truth, unless the POS changed the field itself (a
clock of origin `pos`; one a pulled change set does not count) later than
pili-api's clock for it (a tie goes to pili-api), or, without a clock,
with a change that has not gone out yet. Before merging, the POS pushes
its pending changes (pili-api judges each one) and reads `GET /catalog`
again when something went out. A local value that wins is pushed at the
instant of the local edit, never "now". A language the snapshot does not
name is left alone; an entity only pili-api holds is created on the POS;
an active POS row pili-api lacks is pushed as `_create`s, parents first.
One short transaction per entity, the baseline flip last; the merge's
change ids are `snapshot:<reset_epoch>:<changes_version>:<entity>:<key>:<field>`,
so a merge resumed after a crash does nothing twice, and a merge after
another reset at the same `changes_version` is a new one. Then the
cursor is exactly `changes_version`.

### PUT /catalog and the first sync

The body of section 3 (`exported_at` the instant of the read of the menu,
`"publish": false`) with `export_id`, a UUID the POS makes for each
export. 202 always carries `catalog_version`, `export_id` (echoed),
`catalog_sha256` (hex SHA-256 of the bytes of the `catalog` member as
received), `issues`, `changes_version`, `mode` and `baseline_export_id`.

- `mode` `baseline`: this export made the first sync, with `linked`,
  `created`, `assigned` and `pending` counts, and `pending_keys` (the
  entities waiting for a manual link, above). pili-api matched it with the
  dashboard menu (a code match needs the same normalized French name and
  kind; then by name inside the parent; ambiguous ones wait for a manual
  link in the dashboard), applied the POS's money and till fields, kept
  the dashboard's presentation (names; a linked item's `category_key`,
  unless that category waits; a linked category's `sort_order`, step 6b
  Q3; items', groups' and options' `sort_order` are the POS's),
  created the unmatched POS entities, and gave the dashboard-only ones a
  `d-` key (products `on_pos: false`). `changes_version` is the head
  BEFORE the first sync's own changes, so the POS's pull replays them and
  learns the kept names, categories, category order and the `d-`
  products. The POS values are stamped at `exported_at` (clamped to the
  receive time when more than 2 minutes ahead, the receive time when
  absent), the kept dashboard values at the sync time (step 6b Q2). The
  POS sends `sort_order` on every entity of its export so the created
  entities keep the POS's order.
- `mode` `stored`: the first sync is done; the export is kept (support,
  HubRise publish) and nothing of it reaches the merged catalog.
  `changes_version` is the head; the POS never moves its cursor on it.
- 409 `hubrise_import_active`: stored, but the first sync waits for the
  owner to switch the HubRise import off; the POS treats it as a refusal
  and sends the `PUT` again with backoff. 500: the first sync was rolled
  back; the POS retries.

The POS's first sync: `GET /catalog`; 404 `no_catalog`: the whole menu
(active rows only) goes with `PUT /catalog`. The body is built once and
the SHA-256 is taken over the very `catalog` bytes that go out. Before the
`PUT` the POS remembers every export it sends while the baseline is not
done (`catalog_sent_exports`, migration 99: the catalog, the mark of its
read, its `export_id` and that SHA-256), until the baseline is settled. An
answer is the POS's own when its `export_id` matches one of them, else
its `catalog_sha256` matches the SHA-256 stored when it was sent; a
`baseline_export_id` naming any of them is recognised. The export a
pre-98 database remembered (no `export_id`) is carried over by migration
99, its SHA-256 being that of the catalog text it kept (what such a POS
sent). Then:

- `baseline` and ours: the cursor is its `changes_version`, the changes
  journalled up to the read of the menu and carried by the catalog are
  settled `baseline`, the baseline is done. A pending edit of those keys
  journalled after the read (made while the export travelled) stays
  pending and goes out as it is: it is later than `exported_at`, so it
  wins on both sides (before step 6b, pili-api stamped at its receive
  time and the POS journalled such an edit again; no longer needed).
- `stored` (or `baseline` of another export) whose `baseline_export_id` is
  the remembered export: the first answer got lost; the baseline is done
  and the POS merges `GET /catalog` once (snapshot rule), which also sets
  the cursor.
- A 200 to `GET /catalog` whose `baseline_export_id` is the remembered
  export: same. Any other 200, or a `stored` answer naming another export:
  `pending_pull`, the snapshot merge, never a whole `PUT` onto a catalog
  pili-api already holds.

The worker's baseline and a manual export never run at the same time, so
their answers are recorded in the order they were sent. Once the baseline
is done (or pending a pull), the manual export ("Exporter le catalogue")
runs a sync pass (push, then pull) instead of `PUT /catalog`, then asks
for a publish (below). The POS
pushes, and a manager may export, whenever `pili_api` is configured,
online orders switched on or not; the online orders switch governs only
the orders, their statuses and the sold-out.

Not settled by pili-api's contract (the POS copes either way): the
`change_id`s and origins of the first sync's feed changes (the mock
`crates/pos-pili-api-mock` uses fresh UUIDs, author "first sync", origin
`pos` for the POS's entities and `dashboard` for kept presentation and
`d-` entities). The mock's first sync follows the contract: items by
`code` first, across the menu (the same normalized French name and
`kind` needed, else the pair waits for a manual link), then by name and
kind inside the parent; a linked item keeps the dashboard's names and
category (a `category_key` change of origin `dashboard`, so a POS product
can move into a `d-` category); a linked category keeps the dashboard's
names and `sort_order`; ambiguous matches wait (`pending`). Its own
choices where the contract is silent: categories are matched by name
with the same ambiguity rule; a linked item's `sort_order` is the
export's, else the dashboard's; groups and options are not matched, they
come from the export; a dashboard item whose code differs from the POS
item's is no name match; `pending` counts the export's entities (a
waiting product with its groups and options); a manual link makes the
entity at the first sync's instant. Where the POS's ranges are narrower than pili-api's
(above), a dashboard value outside them stays `invalid` on the POS and the
two sides differ on that field; a non-French establishment's `_create`s
need a French name, which pili-api requires.

### POST /catalog/publish (step 6b)

`{"request_id": "<uuid>"}` asks pili-api to publish the merged catalog
to the platforms; 202 `{publish_id, request_id, state, reason,
changes_version, requested_at, published_at}`, `state` one of `queued`,
`held`, `published`, `failed`. The same `request_id` again answers the
same request (its state now), never a second publish.

- Only a manager's "Synchroniser le menu" (`sync_catalog_now`) and the
  older "Exporter le catalogue" (`export_catalog`) publish: the pass
  first, then the request, only when the pass did not send the whole menu
  as the first sync (that `PUT` never publishes), the first sync is done
  at the end of the pass, and the pass went through entirely (no error,
  nothing left pending); else the answer says why (`publish_skipped`:
  `first_sync` or `incomplete`). A pass that completed the merge of a
  catalog pili-api already held (`pending_pull`, the dashboard's menu)
  does publish: the merged catalog is what the platforms should get, and
  pili-api holds the first merged publish for the owner's confirmation
  anyway. The worker never publishes, and a whole `PUT /catalog` never
  lands on an existing catalog.
- Every press is a row of `catalog_publish_requests` (migration 100,
  never deleted; its state is updated as the request moves) written
  before it is sent, with a new `request_id`, state `sending`. Delivered,
  the row takes pili-api's answer; a 401 marks the token; another 4xx
  makes it `failed`; no answer (network, 5xx, 429) leaves it `sending`,
  and only then does the next press, within 24 hours, send the SAME
  `request_id` again, so a lost answer never publishes twice. Every press
  after an answered request mints a new `request_id`.
- While the last request is `queued` (every 30 s) or `held` (every
  5 minutes), for at most 24 hours, the worker sends the same
  `request_id` again to read its state. A read that gets no answer (or a
  refusal) only records the error: the request keeps its last answered
  state, never `sending` again. An unknown state reads as `queued`.
- `catalog_sync_status` carries the last request (`publish`): the state,
  the reason, who asked and when, `published_at`; and the held changes
  (`waiting_link`) with the keys they wait for (`waiting_keys`).

Step 6b answered the POS's former open questions (manual link, per-field
clocks of a `_create`, the instant of the first sync, the first sync's
order and category, the restore rule); the answers are written in the
paragraphs above.

### Manual link and held changes (answered by pili-api, 2026-12-13)

A manual link stamps the dashboard values it keeps (names, an item's
`category_key`, a category's `sort_order`, allergens the POS left null) at
the export instant: the export's `exported_at`, or the time pili-api
received the export when it has none. If a field clock is already at or
after that instant, the stamp falls just after that clock (pili-api
feat/hubrise 5b87b08). A held change resent after the link therefore wins
when its `changed_at` is later than the export instant, even if it is older
than the link, and loses as `superseded` when it is at or before that
instant (a tie goes to the dashboard). The POS needs no change: held
changes go again unchanged, with the same `change_id` and `changed_at`.
Known limit (pili-api DESIGN.md section 9): a dashboard edit made on an
entity while it waits is not recorded. At the link it counts as of the
export instant, so a POS edit made after the export beats it even when the
dashboard edit came later.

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
