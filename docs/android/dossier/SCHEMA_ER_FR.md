<!-- Repris de docs/SUBMISSION_ARTIFACTS/SCHEMA_ER_FR.md @ 459f463 et adapté à pili-pos-android -->
# Diagramme entité-relation de la base de données - pili-pos-android

**Distributeur :** Bruno Moyse / nuagemagique.dev (Bruxelles, BE)
**Produit :** pili-pos-android 1.0.0 (posSwVersion pili-pos-android/1.0.0)
**Plateforme :** Android 13 (API 33), terminal Sunmi D3 Pro (variante avec services Google)
**Date :** À effectuer (EV-18 : date de dépôt)
**Référence :** §II.C "Relations entre les tables" du manuel de certification.
**Source de vérité :** `crates/pos-db/src/schema.rs`, `schema_hubrise.rs`, `schema_catalog.rs`, `schema_eft.rs`, `schema_till.rs`, `schema_invoicing.rs`, `schema_owner.rs`, `schema_badges.rs`, `schema_weight.rs`, `schema_takeaway.rs`, `schema_zones.rs`, `schema_favourites.rs` et `schema_menu_sync.rs`, assemblés par `crates/pos-db/src/migrate.rs` (le SQL définit le schéma exact ; ce document reflète la révision actuelle : migrations 1 à 11, 20 à 28, 30 et 31, 40 à 42, 60 à 63, 70, 80 et 81, 90 à 99, soit quarante-deux migrations).

Ce document décrit visuellement les relations entre les tables de la
base SQLite `pos.db`. Pour l'inventaire détaillé champ-par-champ,
*voir : SCHEMA_BD_FR.md*. Pour la sécurité et les contraintes,
*voir : SECURITE_BD_FR.md*.

Une note sur les clés : les colonnes `user_insz` (dans `orders`,
`fiscal_events`, `pending_signs`, `staff_shifts`) contiennent l'INSZ de
l'opérateur mais ne portent **aucune clé étrangère** vers `users` : un
événement fiscal garde son INSZ même si l'utilisateur est désactivé ou
retiré. Le lien est applicatif.

---

## 1. Vue d'ensemble par domaines

La base est organisée en 20 domaines logiques, plus la vente au poids (§6 bis) :

```
+-----------------+   +---------------+   +----------------+
|     CATALOG     |   |    ORDERS     |   |    PAYMENTS    |
| categories,     |   | orders,       |   | payments       |
| menu_items,     |   | order_lines   |   | (cash, card,   |
| modifier_groups,|   | (commandes)   |   |  meal_voucher, |
| modifiers,      |   |               |   |  other)        |
| catalog_sync_   |   |               |   |                |
| state           |   |               |   |                |
+--------+--------+   +-------+-------+   +-------+--------+
         |                    |                   |
         +---------+----------+-------------------+
                   |
+------------------v-------------------+
|        FISCAL (append-only)          |
| fiscal_events, fiscal_counters,      |
| order_entries (journal),             |
| booking_periods, pending_signs       |
+-------------+------------------------+
              |
+-------------v-----------+   +---------------------+
|  USERS & PRESTATIONS    |   |   REPORTS (Z)       |
| users (opérateurs INSZ),|   | z_reports           |
| staff_shifts            |   | (archive rapports Z)|
+-------------------------+   +---------------------+

+-----------------------+   +-----------------------------+
|   I18N                |   |  TICKET NUMÉRIQUE (§III.H)  |
|  languages,           |   |  ticket_deliveries (file    |
|  translations         |   |  d'envoi e-mail, partiel)   |
|  (polymorphe vers     |   |  original_prints            |
|   catalog)            |   |  (append-only strict)       |
+-----------------------+   +-----------------------------+

+-------------------------------+   +--------------------------+
|  COMMANDES EN LIGNE (pili-api,|   |  FACTURATION (migration 40)|
|  migrations 20 à 25, 94)      |   |  b2b_customers, invoices,|
|  webshop_orders,              |   |  invoice_sales,          |
|  hubrise_channels,            |   |  peppol_deliveries,      |
|  hubrise_cash_payment_refs,   |   |  peppol_delivery_log     |
|  hubrise_outbox,              |   +--------------------------+
|  pili_api_sync,               |
|  pili_api_failed_orders,      |
|  order_price_changes,         |
|  integration_switches/_log ;  |
|  hubrise_connection (vide),   |
|  hubrise_events (figée)       |
+-------------------------------+

+-------------------------------+   +--------------------------------+
|  PRODUIT ÉPUISÉ (migration 41)|   |  ÉDITEUR DE CARTE (migration 42)|
|  menu_item_sold_out,          |   |  menu_change_log (append-only) |
|  sold_out_log (append-only),  |   +--------------------------------+
|  hubrise_inventory_sync       |
+-------------------------------+

+-------------------------------+   +--------------------------------+
|  PLAN DE SALLE (migration 11) |   |  TERMINAL DE PAIEMENT RELIÉ    |
|  table_plan (plan en vigueur),|   |  (migration 27)                |
|  table_plan_log (append-only) |   |  eft_payments (append-only)    |
+-------------------------------+   +--------------------------------+

+----------------------------------------------------+
|  BADGES DU PERSONNEL (migration 70, option)        |
|  badge_settings (réglage unique), staff_badges     |
|  (liens, retrait seul), badge_log et badge_scans   |
|  (ajout seul)                                      |
+----------------------------------------------------+

+-------------------------------+   +--------------------------------+
|  RÉGLAGES DU PROPRIÉTAIRE     |   |  ALLERGÈNES (migration 61)     |
|  (migration 60)               |   |  menu_item_allergens,          |
|  owner_settings,              |   |  modifier_allergens,           |
|  owner_settings_log et        |   |  allergen_declarations,        |
|  owner_alert_log (ajout seul) |   |  allergen_change_log (ajout    |
+-------------------------------+   |  seul)                         |
                                    +--------------------------------+

+-------------------------------+   +--------------------------------+
|  SERVICE EN PLUSIEURS TEMPS   |   |  BONS CADEAUX (migration 63)   |
|  (migration 62, cuisine)      |   |  gift_vouchers,                |
|  order_line_courses,          |   |  gift_voucher_movements,       |
|  order_course_releases,       |   |  gift_voucher_prints (ajout    |
|  kitchen_slip_entries         |   |  seul)                         |
+-------------------------------+   +--------------------------------+

+----------------------------------------------------+
|  SYNCHRONISATION DE LA CARTE (migrations 95 à 100) |
|  catalog_changes (ajout seul), catalog_change_state|
|  (état final figé), catalog_field_clock,           |
|  catalog_known_keys, catalog_sync_cursor,          |
|  catalog_sent_exports, catalog_pending_keys,       |
|  catalog_publish_requests (jamais supprimée)       |
+----------------------------------------------------+
```

`_migrations_applied` (suivi des migrations) est hors domaine.

---

## 2. Diagrammes ER détaillés

### 2.1 Catalogue et traductions

```
+----------------------+         +----------------------+
|     languages        |         |     translations     |
|----------------------|         |----------------------|
| code         TEXT PK |<--------| lang         TEXT FK |
| name         TEXT    |    1..N | id           INT PK  |
| active       INT     |         | entity_type  TEXT    |
+----------------------+         | entity_id    INT     |
 fr, nl, en, zh (mig. 1)         | field        TEXT    |
 de (migration 7)                | value        TEXT    |
                                 | UNIQUE(entity_type,   |
                                 |  entity_id, field,    |
                                 |  lang)                |
                                 +----------+-----------+
                                            |
                  polymorphe entity_type ∈  |
                  {category, menu_item,      |
                   modifier_group, modifier} |
                                            |
+----------------------+      1   N         |
|     categories       |<-------------------+
|----------------------|
| id           INT PK  |
| external_id  TEXT UK |
| sort_order   INT     |
| color        TEXT    |
| active       INT     |
| hidden       INT (21)|
+----------+-----------+
           |
           | 1..N
           |
+----------v-----------+
|     menu_items       |
|----------------------|
| id           INT PK  |
| external_id  TEXT UK |
| category_id  INT FK  |
| price_cents  INT     |
| vat_code     TEXT    |
| vat_category TEXT    |
| vat_code_takeaway    |
|    TEXT (mig. 2)     |
| open_price   INT (2) |
| kind         TEXT(21)|
| on_pos       INT (21)|
| kitchen_printer INT  |
| sort_order   INT     |
| active       INT     |
+----------+-----------+
           |
           | 1..N
           |
+----------v-----------+
|   modifier_groups    |
|----------------------|
| id           INT PK  |
| external_id  TEXT UK |
| menu_item_id INT FK  |
| min_select   INT     |
| max_select   INT     |
| active       INT (21)|
| sort_order   INT (21)|
+----------+-----------+
           |
           | 1..N
           |
+----------v-----------+      +--------------------------+
|      modifiers       |      |   catalog_sync_state     |
|----------------------|      |--------------------------|
| id           INT PK  |      | source        TEXT PK    |
| external_id  TEXT UK |      | manages_menu  INT        |
| group_id     INT FK  |      | hash          TEXT       |
| price_cents  INT     |      | applied_at    TEXT       |
| sort_order   INT     |      | rejected_at   TEXT       |
| active       INT (21)|      | issues_json   TEXT       |
+----------------------+      | catalog_json  TEXT       |
                              +--------------------------+
                              (table autonome, migration 21 ;
                               ancien import, libérée par la 94)
```

### 2.2 Commandes, lignes, paiements, journal

```
+----------------------+
|       orders         |
|----------------------|
| id           INT PK  |<---------------------------+
| table_number INT     |                            |
| order_type   TEXT    |   (dine_in | takeaway)     |
| status       TEXT    |   (open | closed | voided)|
| user_insz    TEXT    |   (pas de FK)              |
| created_at   TEXT    |                            |
| closed_at    TEXT    |                            |
| subtotal_cents INT   |                            |
| total_cents  INT     |                            |
| hubrise_order_id TEXT|  (UNIQUE partiel)          |
| is_fiscal    INT     |                            |
| source       TEXT    |                            |
| hubrise_status TEXT  |                            |
| service_type TEXT    |                            |
| raw_hubrise_json TEXT|                            |
| pre_bill_at  TEXT (9)|                            |
+---+---------+--------+                            |
    | 1..N    | 1..N                                | N..1
    |         |                                     |
+---v-------+ +--v-------------------+     +--------+--------+
|order_lines| |    order_entries     |     |    payments     |
|-----------| |----------------------|     |-----------------|
| id   PK   | | id           INT PK  |     | id        INT PK|
| order_id  | | order_id     INT FK  |     | order_id  INT FK|
|   FK      | | line_id      INT     |     | method    TEXT  |
| menu_item_| | menu_item_id INT     |     |  cash | card |  |
|  id   FK  | | quantity     INT <>0 |     |  meal_voucher | |
| quantity  | | unit_price_  INT     |     |  other (mig. 8) |
| unit_price| |    cents             |     | amount_cents INT|
|  _cents   | | vat_code     TEXT    |     | created_at TEXT |
| vat_code  | | name         TEXT    |     +-----------------+
| name      | | department_id TEXT   |
| modifiers_| | department_name TEXT |
|  json     | | kind         TEXT    |
| department| |  entry|correction|   |
|  _id,_name| |  refund              |
| created_at| | sent_event_id INT FK |---> fiscal_events (nullable)
+-----------+ | created_at   TEXT    |
 vue           +----------------------+
 consolidée    journal append-only
 (dénormalisée) (triggers, voir §4)
```

### 2.3 Fiscal, périodes, signatures en attente, rapports Z

```
+----------------------+
|    booking_periods   |
|----------------------|
| id           TEXT PK |  (UUID)
| booking_date TEXT    |
| opened_at    TEXT    |
| closed_at    TEXT    |
| closing_event_id INT |---+
| FK (nullable)        |   | CHECK((closed_at IS NULL) =
+----------------------+   |       (closing_event_id IS NULL))
                           v
+----------------------+  +----------------------+
|    fiscal_events     |<-+                      |
|----------------------|                         |
| id           INT PK  |                         |
| event_type   TEXT    |  CHECK N,P,T,C,I,F,S,R  |
| sequence_number INT  |  UNIQUE(event_type,     |
|                      |         sequence_number)|
| order_id     INT FK  |---> orders (nullable)   |
| pos_id       TEXT    |                         |
| terminal_id  TEXT    |                         |
| user_insz    TEXT    |  (pas de FK)            |
| event_data_json TEXT |                         |
| fdm_response_json    |                         |
| fdm_id       TEXT    |                         |
| fdm_datetime TEXT    |                         |
| event_label  TEXT    |                         |
| short_signature TEXT |                         |
| qr_data      TEXT    |                         |
| created_at   TEXT    |                         |
| archived     INT     |                         |
+----+-----------+-----+                         |
     ^           ^                               |
     | 0..1      | 0..1                          |
+----+--------+ +-+----------------------+       |
|  z_reports  | |     pending_signs      |       |
|-------------| |------------------------|       |
| id     PK   | | id            INT PK   |       |
| report_date | | event_label   TEXT     |       |
| sequence_   | | first_ticket_no INT    |       |
|  number INT | | ticket_count  INT 1|2  |       |
|  (non       | | mutation      TEXT     |       |
|  unique)    | | is_training   INT      |       |
| data_json   | | request_body  TEXT     |       |
| fiscal_     | | archive_json  TEXT     |       |
|  event_id FK| | kind, subject TEXT     |       |
| created_at  | | order_id      INT      |       |
+-------------+ | context_json  TEXT     |       |
                | user_insz     TEXT     |       |
                | status  open|signed|   |       |
                |   refused|not_sent     |       |
                | attempts, last_error   |       |
                | fiscal_event_id INT FK |-------+
                | created_at, resolved_at|
                +------------------------+

+--------------------+
|  fiscal_counters   |
|--------------------|
| event_label TEXT PK|
| current_value INT  |
+--------------------+
(table autonome, mise à jour atomique dans la même transaction
 SQLite qui ajoute à fiscal_events, sous le verrou de signature)
```

### 2.4 Utilisateurs et prestations

```
+---------------------+       +---------------------+
|       users         |       |    staff_shifts     |
|---------------------|       |---------------------|
| insz   TEXT PK (11d)|       | id         INT PK   |
| name   TEXT         |  - - -| user_insz  TEXT     |
| role   TEXT         | lien  | started_at TEXT     |
| pin_hash TEXT       | appli-| ended_at   TEXT     |
| active   INT        | catif | started_by TEXT     |
| presence_only INT   |       | ended_by   TEXT     |
+---------------------+       +---------------------+
 role : admin|cashier|waiter   (migration 9 ; index local des postes
 presence_only : 0|1           ouverts par un S WorkIn, clos par un
 (migration 28)                S WorkOut ; sans FK ; started_by et
                               ended_by : migration 28, INSZ de qui a
                               enregistré, NULL avant)
```

### 2.5 Ticket numérique et impressions d'original

```
+--------------------------+
|   ticket_deliveries      |
|--------------------------|
| id              INT PK   |
| fiscal_event_id INT FK   |---+
| medium          TEXT     |   |
| recipient       TEXT     |   | 0..N (au plus 1 en pratique :
|     (nullable)           |   | une seule demande d'e-mail
| recipient_hint  TEXT     |   |  par ticket signé)
| ticket_text     TEXT     |   v
| verification_   TEXT     |  fiscal_events
|     url (null.)          |
| status          TEXT     |
| attempts        INT      |
| next_attempt_at TEXT     |
|     (nullable)           |
| provider_       TEXT     |
|     message_id           |
| last_error      TEXT     |
| fallback_       INT      |
|     printed              |
| created_at      TEXT     |
| updated_at      TEXT     |
+--------------------------+
(fiscal_event_id / ticket_text / medium immuables par trigger ;
 les autres colonnes suivent le cycle de vie pending → sending →
 sent | failed | fallback_printed | purged)

+--------------------------+
|   original_prints        |
|--------------------------|
| fiscal_event_id INT PK,FK|---+
| printed_at      TEXT     |   | 0..1
+--------------------------+   v
                              fiscal_events
(append-only strict : ni DELETE ni UPDATE, même sur printed_at)
```

### 2.6 Commandes en ligne (pili-api, migrations 20 à 25 et 94)

Les commandes arrivent par pili-api, le serveur Pili. Le préfixe
`hubrise_` des tables et des colonnes est historique.

```
+---------------------------+      +---------------------------+
|     hubrise_channels      |      | hubrise_cash_payment_refs |
|---------------------------|      |---------------------------|
| channel        TEXT PK    |      | ref            TEXT PK    |
| kind           TEXT       |      +---------------------------+
| payment_type   TEXT       |
| charge_policy  TEXT       |
+---------------------------+
 (tables de paramétrage, sans FK ; liées à webshop_orders par la valeur
  de `channel` / de la référence de paiement)

+---------------------------+  1..1  +-----------------------+
|      webshop_orders       |------->|        orders         |
|---------------------------| order_id (PK = FK)             |
| order_id        INT PK,FK |        +-----------------------+
| hubrise_order_id TEXT UK  |
| channel, channel_kind     |
| service_type              |
| payment_mode, payment_type|
| fiscal_state              |  p_event_id, n_event_id,
| resolution                |  refund_event_id  FK (nullable)
| attention_json,           |-----------------------> fiscal_events
|  warnings_json, lines_json|
| p_event_id, n_event_id,   |
|  refund_event_id          |
| accepted_by, accepted_at  |
| resolved_at               |
+---------------------------+

+---------------------------+  N..1  +-----------------------+
|   order_price_changes     |------->|        orders         |
|---------------------------| order_id FK                    |
| id              INT PK    |        +-----------------------+
| order_id        INT FK    |  N..1  +-----------------------+
| entry_id        INT FK    |------->|     order_entries     |
| line_id         INT       |        +-----------------------+
| grouping_id     INT >0    |
| change_id, name  TEXT     |
| scope  LINE|EVENT         |
| change_type PUBLIC|INTERNAL
| amount_cents    INT       |
| created_at      TEXT      |
+---------------------------+

+---------------------------+  +---------------------------+
|      pili_api_sync        |  |  pili_api_failed_orders   |
|---------------------------|  |---------------------------|
| id INT PK (= 1, singleton)|  | id            INT PK      |
| order_seq INT (curseur)   |  | external_id   TEXT        |
| last_ok_at, last_error    |  | seq           INT         |
| auth_error_at             |  | error         TEXT        |
| catalog_exported_at,      |  | raw_json      TEXT        |
| catalog_version,          |  | failed_at     TEXT        |
| catalog_export_error      |  +---------------------------+
+---------------------------+  (tables autonomes, migration 94 ;
                                aucun jeton dans la base)

+---------------------------+  +---------------------------+
|    hubrise_connection     |  |      hubrise_outbox       |
|---------------------------|  |---------------------------|
| id INT PK (= 1, singleton)|  | id INT PK, order_id INT   |
| access_token, account_*,  |  | kind patch_order          |
| location_*, catalog_*,    |  |  (create_order : anciens  |
| customer_list_*, scope,   |  |   échos, mis de côté)     |
| base_url, connected_at,   |  | body_json, hubrise_order_id|
| last_poll_at,             |  | private_ref (UNIQUE part.)|
| last_event_cursor,        |  | created_at, attempts,     |
| last_catalog_sync_at,     |  | last_attempt_at, sent_at, |
| auth_error_at, last_error,|  | next_attempt_at, parked_at|
| callback_registered_at    |  | error_msg                 |
+---------------------------+  +---------------------------+
(vidée par la migration 94,    (statuts envoyés à pili-api)
 plus jamais écrite)

+---------------------------+
|      hubrise_events       |
|---------------------------|
| id            TEXT PK     |
| resource_type, event_type |
| payload_json              |
| received_at, processed_at |
| error_msg, attempts,      |
| parked_at                 |
+---------------------------+
(plus écrite ; lignes d'une ancienne version)

+---------------------------+  +---------------------------+
|   integration_switches    |  |   integration_switch_log  |
|---------------------------|  |---------------------------|
| name TEXT PK ('hubrise')  |  | id INT PK                 |
| enabled, config_value INT |  | name TEXT, enabled INT    |
| changed_at, changed_by    |  | source config|admin       |
+---------------------------+  | changed_by, changed_at    |
                               +---------------------------+
                               (append-only par triggers)
```

### 2.7 Facturation et Peppol (migration 40)

```
+------------------+   1..n   +---------------+   1..n   +-----------------+
|  b2b_customers   |<---------|   invoices    |---------->|  invoice_sales  |
|------------------|          |---------------|           |-----------------|
| id INT PK        |          | id INT PK     |           | invoice_id FK   |
| vat_number UNIQ  |          | invoice_seq   |           | sale_fiscal_    |
| name, street,    |          | invoice_no    |           |   event_id UNIQ |
| postal_code,     |          | customer_id FK|           | position        |
| city, country    |          | customer_json |           +--------+--------+
| peppol_status    |          | issue_date    |                    |
| peppol_checked_at|          | total_cents   |                    | n..1
+------------------+          | vat_json      |                    v
                              | fiscal_event_ |              fiscal_events
                              |   id FK UNIQ  |--------------> (event_type='I'
                              +-------+-------+                 et ventes 'N')
                                      | 1..n
                                      v
+--------------------------+   +--------------------------+
|   peppol_deliveries      |   |   peppol_delivery_log    |
|--------------------------|   |--------------------------|
| id              INT PK   |<--| delivery_id FK           |
| fiscal_event_id INT FK   |   | attempt, outcome         |
| invoice_no      TEXT     |   | http_status, detail, at  |
| customer_endpoint_id     |   +--------------------------+
| ap_vendor, ap_message_id |
| ubl_xml, ap_response_json|   Vue v_invoice_journal :
| status (queued|accepted| |   invoices + fiscal_events
|         failed)          |   + dernier envoi Peppol
| attempts, next_attempt_at|
| last_attempt_at,         |
| parked_at, lookup_status |
| error_msg, created_at,   |
| accepted_at              |
+--------------------------+
(invoices, invoice_sales et peppol_delivery_log sont en ajout seul,
 par déclencheurs)
```

### 2.7 bis Produit épuisé et éditeur de carte (migrations 41 et 42)

```
+---------------------------+   +---------------------------+
|     menu_item_sold_out    |   |       sold_out_log        |
|---------------------------|   |---------------------------|
| menu_item_id INT PK, FK   |   | id INT PK                 |
| until TEXT (NULL = jusqu'à|   | menu_item_id FK           |
|   réactivation)           |   | action set|clear|expired  |
| set_by, set_at            |   | until, by, at             |
+---------------------------+   +---------------------------+
                                (ajout seul, par déclencheurs)

+---------------------------+   +---------------------------+
|  hubrise_inventory_sync   |   |    menu_change_log        |
|---------------------------|   |---------------------------|
| menu_item_id INT PK, FK   |   | id INT PK                 |
| sku_ref, dirty, version   |   | entity_type, entity_id    |
| attempts, next_attempt_at |   | action create|update      |
| last_attempt_at, parked_at|   | before_json, after_json   |
| error_msg, synced_at      |   | changed_by, changed_at    |
+---------------------------+   +---------------------------+
                                (ajout seul, par déclencheurs)
```

### 2.7 ter Synchronisation de la carte (migrations 95 à 100)

```
+---------------------------+  1   1  +---------------------------+
|      catalog_changes      |---------|   catalog_change_state    |
|---------------------------|         |---------------------------|
| id INT PK                 |         | change_id TEXT PK, FK     |
| change_id TEXT UNIQUE     |         | state pending|applied|    |
| origin pos|dashboard      |         |   superseded|invalid|     |
| author                    |         |   baseline|carried        |
| entity category|item|     |         | remote_version, message   |
|   group|option            |         | attempts, last_attempt_at |
| key, field, value_json    |         | settled_at, retry_at (99, |
| changed_at, recorded_at   |         |   plus utilisé)           |
+---------------------------+         | held_reason, held_entity, |
                                      |   held_key (100)          |
                                      +---------------------------+
                                      (naît pending ; état final figé ;
(ajout seul, par déclencheurs)          jamais supprimée)

+---------------------------+  +---------------------------+
|    catalog_field_clock    |  |    catalog_known_keys     |
|---------------------------|  |---------------------------|
| entity, key, field (PK)   |  | entity, key (PK)          |
| changed_at, change_id     |  | known_at                  |
| origin                    |  +---------------------------+
+---------------------------+

+---------------------------+  +---------------------------+
|    catalog_sync_cursor    |  |   catalog_sent_exports    |
|---------------------------|  |---------------------------|
| id INT PK (= 1)           |  | id INT PK                 |
| changes_version, baseline |  | export_id UNIQUE, sha256  |
| baseline_at, failures     |  | catalog, mark, sent_at    |
| next_attempt_at           |  +---------------------------+
| last_error(_code)         |  (99 ; vidée après la première
| last_push_at              |   synchronisation)
| sent_catalog, sent_mark,  |
|   sent_at                 |
| last_pull_at, pull_error, |
|   pull_error_code (96-97) |
| sent_export_id,           |
|   sent_sha256 (98)        |
| reset_epoch (99)          |
| pending_keys_at,          |
|   restoring (100)         |
+---------------------------+

+---------------------------+  +---------------------------+
|    catalog_pending_keys   |  |  catalog_publish_requests |
|---------------------------|  |---------------------------|
| entity, key (PK)          |  | id INT PK                 |
| reason, message           |  | request_id UNIQUE         |
| listed_at                 |  | requested_by,             |
+---------------------------+  |   requested_at            |
(100 ; cache remplacé à        | state sending|queued|     |
 chaque lecture de la liste)   |   held|published|failed   |
                               | publish_id, reason,       |
                               |   changes_version         |
                               | server_requested_at,      |
                               |   published_at            |
                               | error, error_code,        |
                               |   checked_at              |
                               +---------------------------+
                               (100 ; mise à jour en place,
                                jamais supprimée)
```

Aucune clé étrangère vers la carte, `orders` ou `fiscal_events` : `entity`
et `key` désignent un élément de la carte par sa clé stable. Une
modification reçue écrit la carte et `menu_change_log` (§2.7 bis) comme
l'éditeur.

### 2.8 Plan de salle (migration 11)

```
+---------------------------+  +---------------------------+
|        table_plan         |  |      table_plan_log       |
|---------------------------|  |---------------------------|
| id INT PK (toujours 1)    |  | id INT PK                 |
| plan TEXT ("1-12, 20-25") |  | plan TEXT                 |
| config_plan TEXT          |  | source config|admin       |
| changed_at TEXT           |  | changed_by TEXT           |
| changed_by TEXT (INSZ ou  |  | changed_at TEXT           |
|   NULL pour pos.json)     |  +---------------------------+
+---------------------------+  (append-only par triggers)
```

Aucune clé étrangère : le plan ne porte que des numéros de table, et
`changed_by` est l'INSZ du Gérant (lien applicatif). Les commandes
gardent leur numéro de table (`orders.table_number`) ; le plan ne
détermine que les tables que l'écran des tables affiche, plus toute table
hors plan qui a une commande ouverte.

### 2.9 Terminal de paiement relié (migration 27)

```
+----------------------------------+
|           eft_payments           |
|----------------------------------|
| id INT PK                        |
| reference TEXT UNIQUE (UUID)     |
| order_id INT FK ---------------------> orders
| terminal_kind TEXT               |
| amount_cents INT > 0             |
| status sent|approved|declined|   |
|   cancelled|unknown|not_sent     |
| card_type debit|credit|unknown   |
| brand, terminal_reference,       |
| authorisation_code, masked_pan,  |
| customer_receipt, detail TEXT    |
| user_insz TEXT (pas de FK)       |
| created_at, resolved_at TEXT     |
| used_event_id INT FK ----------------> fiscal_events (nullable)
+----------------------------------+
 ajout seul par triggers (voir §4)
```

Une ligne par paiement demandé au terminal, écrite avant l'appel. Elle
référence sa commande et, une fois la vente signée, l'événement N qui l'a
réglée (`used_event_id`, une seule fois). Un paiement `approved` impose
un `card_type` (`CHECK`).

### 2.10 Badges du personnel (migration 70)

```
+----------------------------------+
|          badge_settings          |   une seule ligne (id = 1)
|----------------------------------|
| reader off|nfc|usb               |
| login_enabled 0|1                |
| wedge_max_gap_ms, wedge_min_len, |
| wedge_max_len                    |
| key_check, changed_at/by         |
+----------------------------------+

+----------------------------------+        +-------------------------------+
|           staff_badges           |        |           badge_log           |
|----------------------------------|        |-------------------------------|
| id INT PK                        |<-------| badge_id INT FK (nullable)    |
| badge_hash TEXT(64) (HMAC)       |        | action link|revoke|settings   |
| user_insz TEXT FK ----------------------> users.insz                      |
| linked_at, linked_by TEXT        |        | user_insz, detail, changed_by |
| revoked_at, revoked_by TEXT      |        | changed_at                    |
| revoke_reason manager|           |        +-------------------------------+
|   deactivated|key_changed        |
+----------------------------------+        +-------------------------------+
 index unique partiel : une empreinte        |          badge_scans          |
 active ; un badge actif par employé         |-------------------------------|
                                             | outcome clock_in|clock_out|   |
                                             |  presence_failed|login|...   |
                                             | user_insz, badge_ref(12), ... |
                                             +-------------------------------+
```

`staff_badges.user_insz` est, contrairement aux colonnes `user_insz` des
tables fiscales, une clé étrangère vers `users` : un badge ne désigne
qu'un employé connu. Les journaux `badge_log` et `badge_scans` gardent
l'INSZ sans clé étrangère. Le numéro du badge n'apparaît dans aucune
colonne (`SECURITE_BD_FR.md` §2.5).

### 2.11 Fonctions du propriétaire (migrations 60 à 63)

```
+---------------------------+   +---------------------------+
|      owner_settings       |   |    owner_settings_log     |
|---------------------------|   |---------------------------|
| key TEXT PK               |   | id INT PK                 |
| value_json                |   | key, value_json           |
| changed_at, changed_by    |   | changed_by, changed_at    |
+---------------------------+   +---------------------------+
                                (ajout seul, par déclencheurs)
+---------------------------+
|      owner_alert_log      |   (ajout seul, par déclencheurs)
|---------------------------|
| id INT PK                 |
| kind, transition, detail  |
| outcome, http_status      |
| created_at                |
+---------------------------+

+---------------------------+   +---------------------------+
|   menu_item_allergens     |   |    modifier_allergens     |
|---------------------------|   |---------------------------|
| menu_item_id FK  } PK     |   | modifier_id FK   } PK     |
| allergen (14)    }        |   | allergen (14)    }        |
| level contains|may_contain|   | level contains|may_contain|
+---------------------------+   +---------------------------+
+---------------------------+   +---------------------------+
|  allergen_declarations    |   |   allergen_change_log     |
|---------------------------|   |---------------------------|
| entity_type } PK          |   | id INT PK                 |
| entity_id   }             |   | entity_type, entity_id    |
| source catalog|local      |   | before_json, after_json   |
| declared_at, declared_by  |   | source, changed_by/at     |
+---------------------------+   +---------------------------+
                                (ajout seul, par déclencheurs)

+---------------------------+   +---------------------------+
|    order_line_courses     |   |   order_course_releases   |
|---------------------------|   |---------------------------|
| line_id INT PK (sans FK)  |   | order_id FK } PK          |
| order_id FK -> orders     |   | course 1-3  }             |
| course 0-3, set_by/at     |   | released_by, released_at  |
+---------------------------+   +---------------------------+
+---------------------------+
|   kitchen_slip_entries    |
|---------------------------|
| entry_id PK, FK ----------------> order_entries.id
| course 0-3, printed_at    |
| slip immediate|release|   |
|      sale                 |
+---------------------------+

+---------------------------+        +---------------------------+
|       gift_vouchers       |        |  gift_voucher_movements   |
|---------------------------|        |---------------------------|
| id INT PK                 |<-------| voucher_id FK             |
| code TEXT UNIQUE (12)     |        | kind issue|redeem|cancel  |
| face_value_cents > 0      |        | amount_cents (signé)      |
| issued_on, expires_on     |        | fiscal_event_id FK -------+--> fiscal_events.id
| training 0|1              |        | order_id, created_at      |
| issue_event_id FK --------+--> fiscal_events.id               |
| issue_order_id,           |        +---------------------------+
| issue_line_id UNIQUE      |        +---------------------------+
+---------------------------+<-------| gift_voucher_prints       |
                                     | voucher_id FK             |
                                     | kind original|duplicate|  |
                                     |      balance              |
                                     | printed_by, printed_at    |
                                     +---------------------------+
 (les trois tables des bons : ajout seul, par déclencheurs)
```

Les tables du service en plusieurs temps (fonction retirée en 1.0.3 : ni
lues ni écrites) sont des données de cuisine :
aucune n'est lue pour construire une requête de signature. Le produit
système qui vend un bon (`menu_items` 990001, `external_id`
`pili:gift-voucher`, taux X) et sa catégorie (990000, `pili:system`) sont
inactifs et cachés de l'éditeur de carte (`SCHEMA_BD_FR.md` §2.9.5).

---

## 3. Relations principales (verbalisées)

| De → Vers | Cardinalité | Sémantique |
|---|---|---|
| `categories` → `menu_items` | 1 → N | Une catégorie contient N articles de menu |
| `menu_items` → `modifier_groups` | 1 → N | Un article peut avoir N groupes de modificateurs (sauce, cuisson, ...) |
| `modifier_groups` → `modifiers` | 1 → N | Chaque groupe contient N options (Soja, Wasabi, ...) |
| `orders` → `order_lines` | 1 → N | Une commande contient N lignes |
| `order_lines` → `menu_items` | N → 1 | Référence vers l'article (nom + prix copiés, figés) |
| `order_lines` (note de cuisine) | - | Colonnes locales `kitchen_note` et `kitchen_note_printed` (migration 31), sans clé : jamais copiées dans `order_entries`, jamais envoyées au FDM |
| `orders` → `order_entries` | 1 → N | Le journal chronologique de la commande (ajouts, corrections, remboursements) |
| `order_entries` → `fiscal_events` | N → 0..1 | `sent_event_id` : l'événement P ou N qui a transmis l'entrée |
| `orders` → `payments` | 1 → N | Une commande peut être réglée par N paiements (split, chèques-repas) |
| `orders` → `eft_payments` | 1 → 0..N | Les paiements demandés au terminal relié pour cette commande (aucun sans terminal relié) |
| `eft_payments` → `fiscal_events` | N → 0..1 | `used_event_id` : l'événement N qui a réglé le paiement accepté |
| `orders` → `fiscal_events` | 1 → 0..N | Une commande peut générer 0 (open) à plusieurs events fiscaux (P → N, ou N + C copie, etc.) |
| `fiscal_events` → `orders` | N → 0..1 | Un event fiscal référence 0 (events système comme S, F-WAR) ou 1 commande |
| `users` → `orders` / `fiscal_events` / `pending_signs` / `staff_shifts` | 1 → N | Par la valeur de `user_insz` ; **aucune clé étrangère** (lien applicatif) |
| `booking_periods` → `fiscal_events` | 0..1 → 1 | `closing_event_id` : l'événement R qui clôt la période ; un événement ne peut être archivé dans une période close |
| `pending_signs` → `fiscal_events` | 0..1 → 1 | `fiscal_event_id` : l'événement archivé (premier événement si `ticket_count = 2`) |
| `z_reports` → `fiscal_events` | 0..1 → 1 | Chaque Z archive un event R correspondant. `sequence_number` n'est pas unique (la contrainte d'unicité est portée par `fiscal_events`) |
| `peppol_deliveries` → `fiscal_events` | 0..1 → 1 | Liée à un event I ; une ligne par facture envoyée sur Peppol |
| `invoices` → `fiscal_events` | 1 → 1 | L'événement I de la facture (unique) |
| `invoice_sales` → `invoices`, `fiscal_events` | N → 1 et 1 → 1 | Les ventes N couvertes par la facture ; une vente figure sur une seule facture (unique) |
| `invoices` → `b2b_customers` | N → 0..1 | Le client ; la facture garde son instantané |
| `peppol_delivery_log` → `peppol_deliveries` | N → 1 | Une ligne par tentative d'envoi |
| `menu_item_sold_out`, `sold_out_log`, `hubrise_inventory_sync` → `menu_items` | 0..1 → 1, N → 1, 0..1 → 1 | Produit épuisé et sa transmission à pili-api (`PUT /inventory`) |
| `menu_item_allergens` → `menu_items`, `modifier_allergens` → `modifiers` | N → 1 | Allergènes déclarés d'un produit ou d'une option (migration 61) ; `allergen_declarations` et `allergen_change_log` désignent l'élément par (`entity_type`, `entity_id`), sans clé étrangère |
| `order_line_courses`, `order_course_releases` → `orders` | N → 1 | Temps de cuisine des lignes et temps libérés (migration 62) ; `line_id` sans clé étrangère |
| `kitchen_slip_entries` → `order_entries` | 0..1 → 1 | Ligne du journal imprimée sur un ticket de cuisine ou de bar |
| `gift_vouchers` → `fiscal_events` | N → 1 | `issue_event_id` : l'événement N ou T de la vente du bon (migration 63) |
| `gift_voucher_movements` → `gift_vouchers`, `fiscal_events` | N → 1 | Émission, utilisation ou annulation d'un bon, avec l'événement signé qui l'a causée |
| `gift_voucher_prints` → `gift_vouchers` | N → 1 | Original, duplicata ou solde imprimé |
| `ticket_deliveries` → `fiscal_events` | 0..N → 1 | Une ligne par ticket dont le support demandé inclut l'e-mail (`DIGITAL`/`PAPER_DIGITAL`) ; ajoutée dans la même transaction que l'event N/T/C correspondant |
| `original_prints` → `fiscal_events` | 0..1 → 1 | Au plus une ligne par événement dont l'original a été imprimé (contrainte de clé primaire = garde applicative contre une seconde impression) |
| `webshop_orders` → `orders` | 1 → 1 | Une ligne par commande en ligne, à côté de sa ligne `orders` |
| `webshop_orders` → `fiscal_events` | N → 0..1 | `p_event_id`, `n_event_id`, `refund_event_id` |
| `order_price_changes` → `orders`, `order_entries` | N → 1 | Remises d'une commande en ligne, par ligne du journal ; `line_id` désigne la ligne d'`order_lines` |
| `till_discounts` → `orders`, `order_entries` | N → 1 | Pose ou retrait d'une remise de caisse (motif et Gérant, jamais envoyés au FDM) ; `line_id` NULL pour une remise de commande |
| `translations` → (polymorphe) | N → 1 | Traduction d'un champ d'une entité (category / menu_item / modifier_group / modifier) dans une langue (FR / NL / DE / EN / ZH) |
| `translations` → `languages` | N → 1 | Référence le code langue |
| `fiscal_counters` (autonome) | - | Pas de FK ; clé `event_label` ∈ {N, P, T, C, I, F, S, R} |

---

## 4. Append-only et intégrité

Les tables ci-dessous sont protégées **au niveau de la base** par des triggers SQLite (`RAISE(ABORT, ...)`), en plus de la discipline applicative :

| Table | Triggers | Effet |
|---|---|---|
| `fiscal_events` | `fiscal_events_no_delete`, `fiscal_events_no_rewrite` | Ni DELETE, ni UPDATE |
| `fiscal_events` | `fiscal_events_period_open` (BEFORE INSERT) | Refuse un événement dont le `bookingPeriodId` désigne une période close |
| `z_reports` | `z_reports_no_delete`, `z_reports_no_rewrite` | Ni DELETE, ni UPDATE |
| `scale_weighings` | `scale_weighings_no_delete`, `scale_weighings_no_update` | Ni DELETE, ni UPDATE |
| `scale_check_log` | `scale_check_log_no_delete`, `scale_check_log_no_update` | Ni DELETE, ni UPDATE |
| `order_entries` | `order_entries_no_delete`, `order_entries_no_rewrite`, `order_entries_till_op_fixed`, `order_entries_weight_fixed` | Pas de DELETE ; UPDATE interdit sauf `sent_event_id` ; la marque `till_op` (migration 30) et le poids d'une pesée, `weight_grams` et `weighed_amount_cents` (migration 80), ne changent jamais |
| `booking_periods` | `booking_periods_no_reopen`, `booking_periods_no_delete` | Une période close ne change plus ; pas de DELETE |
| `ticket_deliveries` | `ticket_deliveries_no_delete`, `ticket_deliveries_no_rewrite` | Pas de DELETE ; `fiscal_event_id`, `ticket_text`, `medium` immuables (les autres colonnes suivent le cycle de vie de l'envoi : append-only **partiel**) |
| `original_prints` | `original_prints_no_delete`, `original_prints_no_update` | Ni DELETE, ni UPDATE, aucune exception |
| `pending_signs` | `pending_signs_request_immutable`, `pending_signs_context_on_resolution`, `pending_signs_no_reopen`, `pending_signs_no_delete` | Ce qui a été envoyé est immuable ; une ligne résolue ne change plus ; pas de DELETE |
| `order_price_changes` | `order_price_changes_no_delete`, `order_price_changes_no_update` | Ni DELETE, ni UPDATE |
| `till_discounts` | `till_discounts_no_delete`, `till_discounts_no_update` | Ni DELETE, ni UPDATE |
| `integration_switch_log` | `integration_switch_log_no_update`, `integration_switch_log_no_delete` | Ni DELETE, ni UPDATE |
| `table_plan_log` | `table_plan_log_no_update`, `table_plan_log_no_delete` | Ni DELETE, ni UPDATE |
| `invoices` | `invoices_no_update`, `invoices_no_delete` | Ni DELETE, ni UPDATE |
| `invoice_sales` | `invoice_sales_no_update`, `invoice_sales_no_delete` | Ni DELETE, ni UPDATE |
| `peppol_delivery_log` | `peppol_delivery_log_no_update`, `peppol_delivery_log_no_delete` | Ni DELETE, ni UPDATE |
| `sold_out_log` | `sold_out_log_no_update`, `sold_out_log_no_delete` | Ni DELETE, ni UPDATE |
| `menu_change_log` | `menu_change_log_no_update`, `menu_change_log_no_delete` | Ni DELETE, ni UPDATE |
| `eft_payments` | `eft_payments_no_delete`, `eft_payments_starts_sent`, `eft_payments_request_fixed`, `eft_payments_status_moves`, `eft_payments_answer_final`, `eft_payments_used_once` | Pas de DELETE ; une ligne naît `sent` et non utilisée ; la demande (commande, montant, référence, opérateur) est immuable ; seuls `sent` et `unknown` changent de statut ; une réponse définitive ne change plus (hors `used_event_id`, posé une fois pour un paiement `approved`) |
| `staff_badges` | `staff_badges_no_delete`, `staff_badges_revoke_only` | Pas de DELETE ; la seule modification possible est un retrait, une fois (l'empreinte, l'INSZ et les données de lien sont immuables) |
| `badge_log` | `badge_log_no_update`, `badge_log_no_delete` | Ni DELETE, ni UPDATE |
| `badge_scans` | `badge_scans_no_update`, `badge_scans_no_delete` | Ni DELETE, ni UPDATE |
| `owner_settings_log` | `owner_settings_log_no_update`, `owner_settings_log_no_delete` | Ni DELETE, ni UPDATE |
| `owner_alert_log` | `owner_alert_log_no_update`, `owner_alert_log_no_delete` | Ni DELETE, ni UPDATE |
| `allergen_change_log` | `allergen_change_log_no_update`, `allergen_change_log_no_delete` | Ni DELETE, ni UPDATE |
| `gift_vouchers` | `gift_vouchers_no_update`, `gift_vouchers_no_delete` | Ni DELETE, ni UPDATE |
| `gift_voucher_movements` | `gift_voucher_movements_no_update`, `gift_voucher_movements_no_delete` | Ni DELETE, ni UPDATE |
| `gift_voucher_prints` | `gift_voucher_prints_no_update`, `gift_voucher_prints_no_delete` | Ni DELETE, ni UPDATE |
| `catalog_changes` | `catalog_changes_no_replace`, `catalog_changes_no_update`, `catalog_changes_no_delete` | Ni DELETE, ni UPDATE, ni INSERT sur une ligne existante (donc pas de `INSERT OR REPLACE`) |
| `catalog_change_state` | `catalog_change_state_starts_pending`, `catalog_change_state_final`, `catalog_change_state_no_delete` | Une ligne naît `pending`, une fois ; un état final ne change plus ; pas de DELETE |
| `catalog_publish_requests` | `catalog_publish_requests_no_delete` | Pas de DELETE (une ligne est mise à jour à chaque nouvel état) |

Soit 72 triggers, tous ceux que crée `crates/pos-db` (`CREATE TRIGGER`), sur 31 tables.

Pour les autres tables (catalogue, commandes en cours, paiements, utilisateurs, `staff_shifts`, tables des commandes en ligne hors journal) les opérations UPDATE/DELETE sont autorisées via la couche commandes. Les `orders` sont marquées `status='closed'` ou `status='voided'` plutôt que supprimées. L'éditeur de carte met à jour ses lignes en place ; l'historique fiscal ne dépend pas de ces lignes (nom et prix sont figés dans `order_lines` / `order_entries`).

La contrainte `UNIQUE(event_type, sequence_number)` de `fiscal_events` empêche tout doublon de compteur fiscal au niveau base, par type d'événement. La table `fiscal_counters` est mise à jour atomiquement dans la même transaction SQLite que l'insert dans `fiscal_events`, sous le verrou de signature unique (cf. *STRATEGIE_COMPTEURS_FR.md* §5). Les requêtes de signature en attente de réponse sont conservées dans `pending_signs` (cf. *SCHEMA_BD_FR.md* §3.9).

---

## 5. Indexes

Index explicites (hors index implicites des clés primaires et des contraintes UNIQUE) :

| Table | Index | Colonnes | Raison |
|---|---|---|---|
| `translations` | `idx_translations_lookup` | `entity_type, entity_id, lang` | Lookup rapide pour le rendu UI multilingue |
| `orders` | `idx_orders_hubrise_order_id` (unique partiel, `WHERE hubrise_order_id IS NOT NULL`) | `hubrise_order_id` | Ingestion idempotente des commandes en ligne |
| `order_entries` | `idx_order_entries_order` | `order_id, id` | Relire le journal d'une commande dans l'ordre |
| `booking_periods` | `idx_booking_periods_one_open` (unique partiel, `WHERE closed_at IS NULL`) | `(closed_at IS NULL)` | Au plus une période ouverte |
| `ticket_deliveries` | `idx_ticket_deliveries_due` | `status, next_attempt_at` | Sélection rapide des envois dus par le worker de réessai (§III.H) |
| `staff_shifts` | `idx_staff_shifts_open` | `user_insz, ended_at` | Retrouver le poste ouvert d'un employé |
| `pending_signs` | `idx_pending_signs_one_open` (unique partiel, `WHERE status = 'open'`) | `(status)` | Au plus une requête de signature ouverte |
| `pending_signs` | `idx_pending_signs_order` | `order_id, status` | Retrouver la requête en attente d'une commande |
| `peppol_deliveries` | `idx_peppol_deliveries_invoice` | `invoice_no` | Recherche par numéro de facture (table inutilisée en v1.0.0) |
| `hubrise_events` | `idx_hubrise_events_pending` (partiel, `WHERE processed_at IS NULL`) | `received_at` | Ancienne file d'événements HubRise (plus écrite) |
| `hubrise_outbox` | `idx_hubrise_outbox_pending` (partiel, `WHERE sent_at IS NULL`) | `created_at` | Statuts restant à envoyer |
| `hubrise_outbox` | `idx_hubrise_outbox_private_ref` (unique partiel, `WHERE private_ref IS NOT NULL`) | `private_ref` | Anciens échos de ventes : un seul par commande |
| `hubrise_outbox` | `idx_hubrise_outbox_order` (partiel, `WHERE sent_at IS NULL`) | `hubrise_order_id, id` | Envoi dans l'ordre, par commande |
| `webshop_orders` | `idx_webshop_orders_state` | `fiscal_state, resolution` | Liste des commandes en ligne par état |
| `order_price_changes` | `idx_order_price_changes_order` | `order_id, entry_id` | Remises d'une commande |
| `till_discounts` | `idx_till_discounts_order` | `order_id, id` | Remises de caisse d'une commande |
| `eft_payments` | `idx_eft_payments_order` | `order_id` | Paiements carte d'une commande |
| `eft_payments` | `idx_eft_payments_open` (partiel, `WHERE status IN ('sent','unknown')`) | `status` | Paiements qui attendent encore leur réponse |
| `owner_alert_log` | `idx_owner_alert_log_kind` | `kind, id` | Dernier message d'une alerte |
| `allergen_change_log` | `idx_allergen_change_log_entity` | `entity_type, entity_id, id` | Historique d'un produit ou d'une option |
| `order_line_courses` | `idx_order_line_courses_order` | `order_id` | Temps des lignes d'une commande |
| `gift_voucher_movements` | `idx_gift_voucher_movements_voucher` | `voucher_id, id` | Solde et historique d'un bon |
| `catalog_changes` | `idx_catalog_changes_field` | `entity, key, field` | Changements d'un champ |
| `catalog_changes` | `idx_catalog_changes_origin` | `origin` | Changements de la caisse à envoyer |
| `catalog_change_state` | `idx_catalog_change_state_state` | `state` | Changements en attente |

Index implicites utiles : `fiscal_events` (`id`, `UNIQUE(event_type, sequence_number)`), `users` (`insz`), `translations` (`UNIQUE(entity_type, entity_id, field, lang)`), `webshop_orders` (`order_id`, `hubrise_order_id`).

Des indexes additionnels peuvent être ajoutés en post-cert si des problèmes de performance apparaissent à plus grande échelle (multi-restaurant). Pour le périmètre mono-terminal (~150 tickets/jour pour un restaurant type), aucun index supplémentaire n'est nécessaire.

---

## 6. Tables des commandes en ligne

Les tables des commandes en ligne (`webshop_orders`, `hubrise_channels`,
`hubrise_cash_payment_refs`, `hubrise_outbox`, `hubrise_events`,
`hubrise_connection`, `order_price_changes`, `integration_switches`,
`integration_switch_log`, `catalog_sync_state`, `pili_api_sync`,
`pili_api_failed_orders`, migrations 20 à 25 et 94, colonnes de la
migration 21) sont décrites dans `SCHEMA_BD_FR.md` §5. Les commandes
arrivent par pili-api ; `hubrise_connection` est vidée par la
migration 94 et `hubrise_events` n'est plus écrite.
Elles ne sont écrites que si l'intégration est activée pour
l'installation (`COMMANDES_EN_LIGNE_FR.md` §2), sauf le journal de
l'interrupteur, qui reçoit au moins la valeur de départ.
`webshop_orders.order_id` référence `orders.id` ; ses colonnes
`p_event_id`, `n_event_id` et `refund_event_id` référencent
`fiscal_events.id`.

---

## 6 bis. Vente au poids

`orders` 1 --- N `scale_weighings` (`order_id`). `scale_weighings.line_id` désigne une ligne de `order_lines` sans clé
étrangère : la pesée d'une ligne retirée reste. `scale_check_log` n'a pas de relation. Détail : `SCHEMA_BD_FR.md` §5 ter.

## 6 ter. Données locales sans effet fiscal (migrations 81, 90 à 93)

- `bowl_option_lines` (81) : `line_id` (PK, ligne d'option) et
  `bowl_line_id` désignent des lignes de `order_lines` sans clé
  étrangère ; `order_id` → `orders` (N → 1). Relie une option payante
  à son bol pesé.
- `takeaway_tags` (90) : `order_id` (PK) → `orders` (1 → 0..1). Numéro
  du jour d'une vente à emporter, unique par `(day, number)`.
- `order_covers` (91) : `order_id` (PK) → `orders` (1 → 0..1). Nombre de
  couverts. La migration 91 ajoute aussi la colonne `zone_names` à
  `table_plan` et `table_plan_log`.
- `favourites_top_sold` et `favourites_cache_meta` (92) : cache sans
  clé étrangère (`menu_item_id` désigne `menu_items`, `last_z_id` un
  rapport Z).
- `till_discounts.pin_reused` (93) : colonne seule, aucune relation
  nouvelle.

Aucune de ces données n'entre dans une requête au FDM. Détail :
`SCHEMA_BD_FR.md` §2.4, §2.10 à §2.12, §5.3 bis, §5 ter.3.

## 6 quater. Synchronisation de la carte (migrations 95 à 100)

Tables locales de la synchronisation avec le tableau de bord pili-api
(§2.7 ter, `SCHEMA_BD_FR.md` §5.7). `catalog_changes`, `catalog_change_state`
et `catalog_field_clock` sont écrites à chaque enregistrement de l'éditeur
et à chaque saisie d'allergènes, sur toute installation ; elles ne sont
envoyées qu'avec la section `pili_api`, commandes en ligne activées ou non.
Les changements reçus, `catalog_known_keys`, `catalog_sync_cursor`,
`catalog_sent_exports` et `catalog_pending_keys` ne sont écrits que par la
synchronisation, `catalog_publish_requests` par la demande de publication
d'un Gérant et la relecture de son état. `catalog_change_state.change_id`
→ `catalog_changes.change_id` (1 → 1) ; les autres tables n'ont pas de clé
étrangère. Aucune de ces données n'entre dans une requête au FDM, un
ticket ou un rapport.

## 7. Versionnement du schéma

Le schéma est versionné via `pos-db::migrate::run_migrations`. La table `_migrations_applied` enregistre chaque migration appliquée (`version`, `name`, `applied_at`). Aucune modification de schéma post-cert n'est possible sans une nouvelle demande de certification (Article 109 du manuel).

Version actuelle du schéma : migrations `1` à `11`, `20` à `28`, `30` et `31`, `40` à `42`, `60` à `63`, `70`, `80` et `81`, puis `90` à `100`
(quarante-trois migrations ; 12 à 19 sont réservées aux correctifs du moteur
certifié) : `initial-schema`, `catalogue-fiscal-fields`,
`booking-periods`, `fiscal-archive-append-only`, `ticket-deliveries`,
`original-prints`, `german-language`, `meal-voucher-payments`,
`shifts-and-pre-bill`, `pending-signs`, `table-plan`, `hubrise-transport`,
`catalog-sync`, `webshop-orders`, `price-changes`,
`platform-charges`, `integration-switch`, `product-codes`,
`eft-payments`, `presence-registration`, `till-discounts`, `kitchen-notes`,
`invoicing`, `sold-out`, `menu-editor`, `owner-settings-alerts`,
`allergens`, `courses`, `gift-vouchers`, `staff-badges`, `sale-by-weight`, `bowl-options`,
`takeaway-tags`, `table-zones-covers`, `favourites-cache`,
`till-discount-pin-reuse`, `pili-api`, `catalog-changes`, `catalog-pull`,
`catalog-error-codes`, `catalog-export-id`, `catalog-sent-exports`,
`catalog-holds-publish` - liste exacte dans
`SCHEMA_BD_FR.md` §6 et `crates/pos-db/src/migrate.rs` (fonction
`registry` : `MIGRATIONS`, `EFT_MIGRATIONS`, `TILL_MIGRATIONS`,
`INVOICING_MIGRATIONS`, `OWNER_MIGRATIONS`, `WEIGHT_MIGRATIONS`,
`TAKEAWAY_MIGRATIONS`, `ZONES_MIGRATIONS`, `FAVOURITES_MIGRATIONS`,
`PIN_REUSE_MIGRATIONS`, `CATALOG_CHANGES_MIGRATIONS`, `HUBRISE_MIGRATIONS`,
`CATALOG_MIGRATIONS`).
Toutes font partie du moteur de l'APK (build `cert`, qui inclut
`hubrise` et `catalog-sync`).
