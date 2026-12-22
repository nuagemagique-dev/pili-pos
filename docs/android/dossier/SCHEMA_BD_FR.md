<!-- Repris de docs/SUBMISSION_ARTIFACTS/SCHEMA_BD_FR.md @ 459f463 et adapté à pili-pos-android -->
# Schéma de la base de données - pili-pos-android

**Distributeur :** Bruno Moyse / nuagemagique.dev (Bruxelles, BE)
**Produit :** pili-pos-android 1.0.0 (posSwVersion pili-pos-android/1.0.0)
**Plateforme :** Android 13 (API 33), terminal Sunmi D3 Pro (variante avec services Google)
**Date :** À effectuer (EV-18 : date de dépôt)

Conformément au §II.C du Manuel de certification SCE 2.0, ce document
liste **chaque table**, **chaque champ**, son **type**, sa **longueur**
(le cas échéant) et sa **description**.

**Moteur** : SQLite 3.x bundled via `rusqlite` (Rust).
**Encodage** : UTF-8.
**Mode** : WAL (Write-Ahead Logging) - atomique crash-safe.
**Fichier vivant** : pos.db, dans le fichier files/engine/pos.db du stockage privé de l'application, jamais sur la carte SD (*PLATEFORME_ANDROID_FR.md* §5).
**Source de vérité du schéma** : `crates/pos-db/src/schema.rs`,
`schema_hubrise.rs`, `schema_catalog.rs`, `schema_eft.rs`, `schema_till.rs`, `schema_invoicing.rs` et `schema_badges.rs`. Le terminal verrouillé n'a pas de shell : le
schéma se lit dans la copie de pos.db de l'export SPF, avec n'importe quel outil SQLite
(*SECURITE_BD_FR.md* §8).

## 1. Tables de référence

### 1.1 `languages`

Langues prises en charge par les traductions multi-langues.

| Champ | Type | Longueur | Description |
|---|---|---|---|
| `code` | TEXT | 2 | Clé primaire. Code ISO 639-1 : `fr`, `nl`, `de`, `en`, `zh` |
| `name` | TEXT | - | Nom de la langue dans cette langue ("Français", "Deutsch", "中文"...) |
| `active` | INTEGER | 1 (booléen) | 1 = langue activée pour ce déploiement, 0 = désactivée |

Données initiales : `fr`, `nl`, `en`, `zh` insérées par la migration
`001` ; `de` ajouté par la migration `007` (§6) pour qu'un catalogue
en région de langue allemande puisse porter des désignations en
allemand (la FK `translations.lang → languages.code` les refusait
sinon) - voir `crates/pos-db/src/migrate.rs`.

### 1.2 `translations`

Table polymorphe : associe une chaîne traduite à n'importe quelle
entité de la base (catégorie, item, modificateur...).

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire auto-incrémentée |
| `entity_type` | TEXT | Type d'entité : `category`, `menu_item`, `modifier_group`, `modifier` |
| `entity_id` | INTEGER | ID de l'entité concernée |
| `field` | TEXT | Nom du champ traduit : typiquement `name`, parfois `description` |
| `lang` | TEXT (FK → `languages.code`) | Code langue de la traduction |
| `value` | TEXT | Texte traduit |

Contrainte d'unicité : `UNIQUE(entity_type, entity_id, field, lang)`.
Index : `idx_translations_lookup(entity_type, entity_id, lang)`.

### 1.3 `categories`

Catégories de menu (ex. "Sushi", "Boissons").

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `external_id` | TEXT (unique) | Clé stable de la catégorie dans le catalogue de pili-api : `pos-c<id>`, donnée au premier enregistrement dans l'éditeur ou au premier export ; `d-<uuid>` pour une catégorie créée dans le tableau de bord pili-api ; ou clé d'un ancien catalogue importé. NULL pour une catégorie jamais enregistrée dans l'éditeur ni exportée |
| `sort_order` | INTEGER | Ordre d'affichage |
| `color` | TEXT | Couleur hexadécimale optionnelle |
| `active` | INTEGER | Drapeau actif (0/1) |
| `hidden` | INTEGER (migration `021`) | 1 = catégorie masquée de la grille de la caisse (ex. frais, articles réservés aux commandes en ligne), 0 par défaut |

### 1.4 `menu_items`

Articles vendus. Chaque article appartient à exactement une
catégorie et porte UN code TVA SCE 2.0 (A/B/C/D/X).

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `external_id` | TEXT (unique) | Clé stable de l'article dans le catalogue de pili-api : `pos-i<id>` (`charge:pos-i<id>` pour un frais), donnée au premier enregistrement dans l'éditeur ou au premier export ; `d-<uuid>` pour un article créé dans le tableau de bord pili-api ; ou clé d'un ancien catalogue importé. Les commandes en ligne la renvoient. NULL pour un article jamais enregistré dans l'éditeur ni exporté |
| `category_id` | INTEGER (FK → `categories.id`) | Catégorie parente |
| `price_cents` | INTEGER | Prix unitaire TVA incluse en centimes d'euro |
| `vat_code` | TEXT | Code TVA SCE en salle : `A`, `B`, `C`, `D`, `X` |
| `vat_category` | TEXT | Catégorie fiscale webshop : `food`, `beverage`, `zero_rated`, `out_of_scope` |
| `vat_code_takeaway` | TEXT (nullable, migration `002`) | Code TVA SCE à emporter, quand il diffère du code en salle (ex. `B`→`C`) ; NULL = le code en salle s'applique aussi à l'emporté |
| `open_price` | INTEGER (migration `002`) | 1 = "prix libre" - l'opérateur saisit le prix unitaire à l'ajout (ex. produit 22010), 0 = prix fixe de `price_cents` |
| `kitchen_printer` | INTEGER | 1 = à envoyer en cuisine, 0 = imprimante caisse seulement |
| `sort_order` | INTEGER | Ordre d'affichage dans la grille |
| `active` | INTEGER | 1 = article disponible, 0 = retiré du menu |
| `kind` | TEXT (migration `021`) | `product` (défaut) ou `charge` (frais d'une commande en ligne : livraison, service) ; contraint |
| `on_pos` | INTEGER (migration `021`) | 1 (défaut) = affiché dans la grille de la caisse, 0 = réservé aux commandes en ligne |

### 1.5 `modifier_groups`

Groupes de modificateurs liés à un article (ex. "Sauce" pour les
sushi).

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `external_id` | TEXT (unique) | Clé stable dans le catalogue de pili-api : `pos-g<id>`, donnée au premier enregistrement dans l'éditeur ou au premier export ; `d-<uuid>` pour un groupe créé dans le tableau de bord. NULL pour un groupe jamais enregistré dans l'éditeur ni exporté |
| `min_select` | INTEGER | Nombre minimum de modificateurs à sélectionner (défaut 0) |
| `max_select` | INTEGER | Nombre maximum (défaut 1) |
| `menu_item_id` | INTEGER (FK → `menu_items.id`) | Article parent |
| `active` | INTEGER (migration `021`) | 1 (défaut) = groupe en vente, 0 = retiré de la vente |
| `sort_order` | INTEGER (migration `021`) | Ordre d'affichage |

### 1.6 `modifiers`

Options individuelles d'un groupe (ex. "Sauce soja").

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `external_id` | TEXT (unique) | Clé stable dans le catalogue de pili-api : `pos-g<groupe>\|pos-o<id>`, donnée au premier enregistrement dans l'éditeur ou au premier export ; `d-<uuid>` pour une option créée dans le tableau de bord. NULL pour une option jamais enregistrée dans l'éditeur ni exportée |
| `group_id` | INTEGER (FK → `modifier_groups.id`) | Groupe parent |
| `price_cents` | INTEGER | Supplément de prix (peut être 0) |
| `sort_order` | INTEGER | Ordre dans le groupe |
| `active` | INTEGER (migration `021`) | 1 (défaut) = option en vente, 0 = retirée de la vente |

Les noms des modificateurs sont dans `translations` (`entity_type` =
`modifier`), pas dans cette table.

## 2. Tables transactionnelles

### 2.1 `orders`

Commandes (dine-in et takeaway). Une commande peut être ouverte
(`open`), fermée (`closed` - encaissée) ou annulée (`voided`).

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `table_number` | INTEGER (nullable) | Numéro de table pour les dine-in |
| `order_type` | TEXT | `dine_in` ou `takeaway` |
| `status` | TEXT | `open`, `closed` ou `voided` |
| `user_insz` | TEXT | INSZ de l'opérateur qui a ouvert la commande |
| `created_at` | TEXT (ISO 8601) | Date / heure d'ouverture |
| `closed_at` | TEXT (nullable) | Date / heure d'encaissement |
| `subtotal_cents` | INTEGER | Sous-total TVA incluse |
| `total_cents` | INTEGER | Total payé en centimes |
| `hubrise_order_id` | TEXT (nullable) | Identifiant pili-api d'une commande en ligne (`id` de la commande externe ; nom de colonne historique) ; NULL pour une commande de la caisse |
| `is_fiscal` | INTEGER | 1 = commande soumise au FDM ; une commande en ligne passe à 1 dès sa signature (P ou N) |
| `source` | TEXT | `pos_local` (caisse), ou canal de la commande en ligne (par exemple `deliveroo` ; `webshop` sans canal) |
| `hubrise_status` | TEXT (nullable) | Statut de la commande en ligne, tel que reçu de pili-api ou envoyé par la caisse (nom de colonne historique) |
| `service_type` | TEXT (nullable) | Livraison, enlèvement ou sur place (commande en ligne) |
| `raw_hubrise_json` | TEXT (nullable) | Commande en ligne reçue de pili-api, convertie au modèle interne, **y compris les données du client** (nom, téléphone, adresse) ; NULL pour une commande de la caisse |
| `pre_bill_at` | TEXT (nullable, migration `009`) | Horodatage de la dernière addition provisoire signée et imprimée (pre-bill), pour que l'écran des tables signale la table dont l'addition est posée ; remis à NULL dès qu'une ligne de la commande change |

### 2.2 `order_lines`

Lignes d'une commande. Dénormalisées (le nom et le prix sont copiés
depuis `menu_items` au moment de l'ajout, pour figer le tarif
historique).

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `order_id` | INTEGER (FK → `orders.id`) | Commande parente |
| `menu_item_id` | INTEGER (FK → `menu_items.id`) | Article référencé |
| `quantity` | INTEGER | Quantité (peut être négative pour les remboursements) |
| `unit_price_cents` | INTEGER | Prix unitaire au moment de l'ajout (figé) |
| `vat_code` | TEXT | Code TVA appliqué (figé) |
| `name` | TEXT | Désignation imprimée (figée) |
| `department_id` | TEXT (nullable, migration `002`) | Département SCE au moment de l'ajout, envoyé au FDM comme `departmentId` et totalisé dans les rapports X/Z |
| `department_name` | TEXT (nullable, migration `002`) | Nom du département au moment de l'ajout, envoyé comme `departmentName` |
| `modifiers_json` | TEXT (nullable) | Modificateurs sélectionnés en JSON |
| `created_at` | TEXT | Date / heure d'ajout |
| `kitchen_note` | TEXT (nullable, migration `031`) | Note de cuisine de la ligne (« sans wasabi »), 60 caractères au plus, écrite par le personnel sur une commande ouverte. Donnée locale : jamais envoyée au FDM, jamais copiée dans `order_entries`, jamais imprimée sur un ticket TVA |
| `kitchen_note_printed` | TEXT (nullable, migration `031`) | Dernière note imprimée sur un bon du bar ou de la cuisine (NULL si aucune) ; une note différente n'est pas encore arrivée en cuisine |

`order_lines` reste la vue consolidée affichée/imprimée ; le journal
chronologique des ajouts/corrections/remboursements est `order_entries`
(§3.4).

### 2.3 `payments`

Paiements enregistrés pour une commande. Plusieurs paiements
possibles par commande (espèces + carte sur un partage, chèques-repas).
Modes limités à `cash`, `card`, `meal_voucher` (migration `008`) et
`other`. Un mouvement de caisse (événement F) n'écrit aucune ligne
`payments`.

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `order_id` | INTEGER (FK → `orders.id`) | Commande payée |
| `method` | TEXT | `cash`, `card`, `meal_voucher` ou `other` (contraint) |
| `amount_cents` | INTEGER | Montant en centimes (positif) |
| `created_at` | TEXT | Date / heure du paiement |

### 2.4 `table_plan`, `table_plan_log` (migration `011`)

Plan de salle : les numéros de table que l'établissement utilise,
écrits en nombres et plages séparés par des virgules (`1-12, 20-25`),
de 1 à 999, 200 tables au plus. Aucune donnée fiscale n'en dépend : le
numéro de table figurait déjà sur la commande et ne change ni le
ticket, ni la charge utile envoyée au FDM.

`table_plan` (une seule ligne, `id` = 1) :

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire, toujours 1 (`CHECK(id = 1)`) |
| `plan` | TEXT | Plan en vigueur, sous sa forme canonique (`1-12, 20-25`) |
| `config_plan` | TEXT | Plan que `pos.json` (clé `tables`, ou 1 à `table_count`) donnait au dernier démarrage |
| `changed_at` | TEXT | Date du dernier changement |
| `changed_by` | TEXT (nullable) | INSZ du Gérant ; NULL pour un changement venu de `pos.json` (pas de clé étrangère) |
| `zone_names` | TEXT (défaut `''`, migration `091`) | Noms facultatifs des lettres de zone (`A · Salle, B · Terrasse`) ; affichage seul |

`table_plan_log` (ajout seul) : une ligne par changement. Champs `id`,
`plan`, `zone_names` (migration `091`), `source` (`config` ou `admin`, contraint), `changed_by` (INSZ du
Gérant, NULL pour `config`) et `changed_at` (défaut `datetime('now')`).
Les déclencheurs `table_plan_log_no_update` et `table_plan_log_no_delete`
refusent `UPDATE` et `DELETE`.

Même règle que l'interrupteur des commandes en ligne (§5.4) : au premier démarrage, ou
quand `pos.json` donne un plan nouveau, ce plan s'applique et est
journalisé (source `config`) ; sinon la dernière valeur reste, y compris
celle qu'un Gérant a fixée dans Réglages (source `admin`). L'écran des
tables affiche les tables du plan, plus toute table hors plan qui a
encore une commande ouverte : aucune commande non réglée n'est donc
masquée.

### 2.5 `eft_payments` Attention : APPEND-ONLY (migration `027`)

Paiements par carte demandés au terminal de paiement relié (réglage
facultatif `payment_terminal` de `pos.json`). Une ligne par paiement
demandé, écrite **avant** l'appel du terminal (statut `sent`) : un
arrêt entre l'appel et la réponse laisse la trace qu'une carte a peut-être
été débitée. La table n'est écrite que si l'installation a un terminal
relié ; elle fait partie du moteur de l'APK, donc de toute installation.

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `reference` | TEXT | Unique. UUID v4 envoyé au terminal (clé d'idempotence, clé de relecture du statut) |
| `order_id` | INTEGER (FK → `orders.id`) | Commande payée |
| `terminal_kind` | TEXT | `worldline_terminal_api`, `ccv_payment_api` ou `ccv_opi` |
| `amount_cents` | INTEGER | Montant demandé en centimes (strictement positif) |
| `status` | TEXT | `sent` (attend la réponse), `approved`, `declined`, `cancelled`, `unknown` (réponse perdue, à redemander) ou `not_sent` (rien n'a été débité) ; contraint |
| `card_type` | TEXT (nullable) | `debit`, `credit` ou `unknown` ; obligatoire pour un paiement `approved` (`CHECK`) |
| `brand` | TEXT (nullable) | Marque de la carte rendue par le terminal (par exemple Bancontact) |
| `terminal_reference` | TEXT (nullable) | Identifiant de transaction du terminal (devient la `reference` de la ligne de paiement signée) |
| `authorisation_code` | TEXT (nullable) | Code d'autorisation |
| `masked_pan` | TEXT (nullable) | Numéro de carte masqué par le terminal ; le numéro complet n'arrive jamais à la caisse |
| `customer_receipt` | TEXT (nullable) | Ticket client du terminal, conservé avec l'approbation |
| `detail` | TEXT (nullable) | Motif du refus, ce qui manque pour un paiement `unknown`, erreur d'un `not_sent` |
| `user_insz` | TEXT | INSZ de l'opérateur qui a demandé le paiement (pas de clé étrangère) |
| `created_at` | TEXT | Date / heure de la demande (défaut `datetime('now')`) |
| `resolved_at` | TEXT (nullable) | Date / heure de la réponse définitive |
| `used_event_id` | INTEGER (FK → `fiscal_events.id`, nullable) | La vente (événement N) qui a réglé ce paiement ; une seule fois |

Index : `idx_eft_payments_order` (`order_id`) et `idx_eft_payments_open`
(partiel, `WHERE status IN ('sent','unknown')`, les paiements qui
attendent encore leur réponse).

Six déclencheurs (`RAISE(ABORT, ...)`), détaillés dans
`SECURITE_BD_FR.md` : `eft_payments_no_delete` (jamais de `DELETE`),
`eft_payments_starts_sent` (une ligne naît `sent` et non utilisée),
`eft_payments_request_fixed` (ce qui a été demandé ne change jamais),
`eft_payments_status_moves` (seuls `sent` et `unknown` évoluent, jamais
vers `sent`), `eft_payments_answer_final` (une réponse `approved`,
`declined`, `cancelled` ou `not_sent` ne change plus) et
`eft_payments_used_once` (seul un paiement `approved` est utilisé, une
fois).

### 2.6 `badge_settings`, `staff_badges`, `badge_log`, `badge_scans` (migration `070`)

Badges du personnel (carte ou porte-clés), pour pointer la présence et se
connecter à la caisse. Option désactivée par défaut ; les quatre tables
existent sur toute installation. **Le numéro du badge n'est jamais
stocké** : seulement une empreinte HMAC-SHA256 calculée avec une clé
(`badge.key`) qui reste hors de la base (`SECURITE_BD_FR.md` §2.5).

`badge_settings` (une seule ligne, `id = 1`) :

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire, CHECK `id = 1` |
| `reader` | TEXT | `off` (par défaut), `nfc` ou `usb` (CHECK) |
| `login_enabled` | INTEGER | 0 par défaut, 1 = connexion par badge pour les Serveurs et les Apprentis (CHECK 0 ou 1) |
| `wedge_max_gap_ms` | INTEGER | Écart maximal entre deux caractères du lecteur USB, 50 par défaut (CHECK 10 à 200) |
| `wedge_min_len` | INTEGER | Longueur minimale du code lu, 6 par défaut (CHECK 4 à 32) |
| `wedge_max_len` | INTEGER | Longueur maximale, 32 par défaut (CHECK 4 à 64 ; CHECK minimum inférieur ou égal au maximum) |
| `key_check` | TEXT (nullable) | 16 premiers caractères hexadécimaux de `HMAC(clé, "pili-badge-check/1")`, qui permet de détecter une clé perdue ; NULL tant qu'aucune clé n'existe |
| `changed_at`, `changed_by` | TEXT | Dernière modification et INSZ du Gérant |

`staff_badges` (jamais supprimée) :

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `badge_hash` | TEXT (64) | Empreinte HMAC-SHA256 en hexadécimal minuscule (CHECK longueur 64) |
| `user_insz` | TEXT | INSZ de l'employé, clé étrangère vers `users(insz)` |
| `linked_at`, `linked_by` | TEXT | Date du lien et INSZ du Gérant qui l'a fait |
| `revoked_at` | TEXT (nullable) | Date du retrait ; NULL = badge actif |
| `revoked_by` | TEXT (nullable) | INSZ du Gérant ; NULL avec le motif `key_changed` (retrait par le moteur) |
| `revoke_reason` | TEXT (nullable) | `manager`, `deactivated` ou `key_changed` (CHECK) |

Index uniques partiels : `staff_badges_active_badge` (une empreinte active
au plus) et `staff_badges_active_user` (un badge actif au plus par
employé) ; après un retrait, le même badge peut être lié de nouveau.
Déclencheurs : `staff_badges_no_delete` (aucune suppression) et
`staff_badges_revoke_only` (la seule modification possible est un retrait,
une seule fois ; l'empreinte, l'INSZ et les données de lien ne changent
jamais).

`badge_log` (ajout seul) : `id`, `action` (`link`, `revoke` ou `settings`),
`badge_id` (clé étrangère vers `staff_badges`), `user_insz`, `detail` (motif
d'un retrait, ou JSON des nouvelles valeurs d'un réglage), `changed_by`
(INSZ du Gérant ; NULL pour le moteur), `changed_at`. Déclencheurs
`badge_log_no_update` et `badge_log_no_delete`.

`badge_scans` (ajout seul) : `id`, `outcome` (`clock_in`, `clock_out`,
`presence_failed`, `login`, `pin_required`, `unknown`, `revoked` ou
`refused`), `user_insz`, `badge_ref` (12 premiers caractères de
l'empreinte, jamais le numéro), `detail` (code du refus ou texte du FDM),
`scanned_at`. Un second passage ignoré par l'anti-rebond de 10 secondes
n'est pas consigné. Déclencheurs `badge_scans_no_update` et
`badge_scans_no_delete`.

### 2.7 `menu_item_sold_out`, `sold_out_log` (migration `041`)

Produit déclaré « Épuisé » (annexe *PRODUIT_EPUISE_FR.md*). Aucun effet
fiscal : ni événement, ni compteur.

`menu_item_sold_out` : l'état courant, une ligne par produit épuisé.

| Champ | Type | Description |
|---|---|---|
| `menu_item_id` | INTEGER (PK, FK → `menu_items.id`) | Produit épuisé |
| `until` | TEXT (nullable) | Fin de la journée commerciale (RFC 3339, décalage de Bruxelles) ; NULL = jusqu'à réactivation |
| `set_by` | TEXT | INSZ de l'opérateur qui l'a déclaré |
| `set_at` | TEXT | Date / heure (défaut `datetime('now')`) |

`sold_out_log` Attention : APPEND-ONLY. Chaque déclaration, levée et expiration.

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `menu_item_id` | INTEGER (FK) | Produit |
| `action` | TEXT | `set`, `clear` ou `expired` (contraint) |
| `until` | TEXT (nullable) | Fin de journée de la déclaration |
| `by` | TEXT (nullable) | INSZ de l'opérateur (NULL pour une expiration) |
| `at` | TEXT | Date / heure |

Index : `idx_sold_out_log_item(menu_item_id)`. Déclencheurs
`sold_out_log_no_update` et `sold_out_log_no_delete`.

### 2.8 `menu_change_log` Attention : APPEND-ONLY (migration `042`)

Journal de l'éditeur de carte (annexe *EDITEUR_CARTE_FR.md*) : chaque
création et chaque modification d'une catégorie, d'un produit, d'un
groupe d'options ou d'une option. L'éditeur écrit les tables de la carte
du §1 ; rien n'y est supprimé (le champ `active` masque un élément).

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `entity_type` | TEXT | `category`, `product`, `modifier_group` ou `modifier` (contraint) |
| `entity_id` | INTEGER | Identifiant de l'élément |
| `action` | TEXT | `create` ou `update` (contraint) |
| `before_json` | TEXT (nullable) | La ligne avant la modification (noms par langue compris) ; NULL à la création |
| `after_json` | TEXT | La ligne après la modification |
| `changed_by` | TEXT | INSZ du gérant ; `pili-api:<auteur>`, `pili-api:pili-api` ou `pili-api:pili-api snapshot` pour une écriture de la synchronisation (§5.7) |
| `changed_at` | TEXT | Date / heure |

Index : `idx_menu_change_log_entity(entity_type, entity_id)`.
Déclencheurs `menu_change_log_no_update` et `menu_change_log_no_delete`.

### 2.9 Fonctions du propriétaire (migrations `060` à `063`)

Quatre migrations ajoutent les réglages du propriétaire et leurs journaux,
les allergènes, le service en plusieurs temps et les bons cadeaux. Elles
font partie du moteur de l'APK (sans option de compilation)
et ne modifient ni ne suppriment aucune table fiscale : elles ajoutent des
tables, et la migration 63 ajoute deux lignes système à la carte.

#### 2.9.1 `owner_settings`, `owner_settings_log` (migration `060`)

`owner_settings` : une ligne par réglage (`key` clé primaire : `alerts`,
`courses`, `gift_vouchers`), `value_json` (validé par le moteur, champs
inconnus refusés), `changed_at`, `changed_by` (INSZ du gérant, nullable).
Une clé absente veut dire « réglages par défaut » (fonction éteinte).

`owner_settings_log` : une ligne par enregistrement (`id`, `key`,
`value_json`, `changed_by`, `changed_at`), écrite dans la même transaction
que `owner_settings` ; un enregistrement identique à la valeur courante
n'écrit rien. Déclencheurs `owner_settings_log_no_update` et
`owner_settings_log_no_delete`.

#### 2.9.2 `owner_alert_log` Attention : APPEND-ONLY (migration `060`)

Une ligne par message d'alerte au propriétaire, envoyé ou non.

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `kind` | TEXT | `fdm`, `printer`, `terminal`, `scale`, `z_missing`, `online_waiting`, `test` (contraint ; `scale` ajouté par la migration `080`, qui reconstruit la table en gardant ses lignes et ses déclencheurs) |
| `transition` | TEXT | `raised`, `reminder`, `resolved`, `test` (contraint) |
| `detail` | TEXT (nullable) | Compteurs, date comptable, noms de canaux ; jamais de donnée personnelle |
| `outcome` | TEXT | `sent`, `failed`, `suppressed` (contraint) |
| `http_status` | INTEGER (nullable) | Code de réponse du service, s'il a répondu |
| `created_at` | TEXT | Date / heure (UTC) |

Index : `idx_owner_alert_log_kind(kind, id)`. Déclencheurs
`owner_alert_log_no_update` et `owner_alert_log_no_delete`.

#### 2.9.3 Allergènes (migration `061`)

Les 14 allergènes de l'annexe II du règlement (UE) 1169/2011, par produit
et par option. Données d'affichage et d'impression, jamais fiscales.

| Table | Clé | Contenu |
|---|---|---|
| `menu_item_allergens` | (`menu_item_id` FK, `allergen`) | `allergen` parmi `gluten`, `crustaceans`, `eggs`, `fish`, `peanuts`, `soybeans`, `milk`, `nuts`, `celery`, `mustard`, `sesame`, `sulphites`, `lupin`, `molluscs` (contraint) ; `level` `contains` ou `may_contain` (contraint) |
| `modifier_allergens` | (`modifier_id` FK, `allergen`) | Mêmes colonnes, pour une option |
| `allergen_declarations` | (`entity_type`, `entity_id`) | `entity_type` `menu_item` ou `modifier` ; `source` `catalog` ou `local` ; `declared_at`, `declared_by` (nullable). Une ligne = liste déclarée, même vide ; sans ligne : information non disponible |
| `allergen_change_log` | `id` | Une ligne par changement réel : `entity_type`, `entity_id`, `before_json`, `after_json`, `source`, `changed_by`, `changed_at` |

Index : `idx_allergen_change_log_entity(entity_type, entity_id, id)`.
Déclencheurs `allergen_change_log_no_update` et
`allergen_change_log_no_delete`. Les lignes système de la carte
(`external_id` commençant par `pili:`) ne reçoivent pas d'allergènes.

#### 2.9.4 Service en plusieurs temps (migration `062`)

La fonction a été retirée en 1.0.3 : les tables restent, le moteur ne les lit plus et n'y écrit plus
(*SERVICES_CUISINE_FR.md*). Données de cuisine uniquement : rien de ces tables n'entre dans une ligne
de commande, une requête de signature, un nom de produit ou un département.

| Table | Clé | Contenu |
|---|---|---|
| `order_line_courses` | `line_id` (sans clé étrangère : le journal d'une ligne corrigée garde son temps) | `order_id` FK, `course` 0 à 3 (contraint), `set_by` (nullable), `set_at`. Sans ligne : temps 0 (Direct). Index `idx_order_line_courses_order(order_id)` |
| `order_course_releases` | (`order_id` FK, `course`) | Temps libéré par « Envoyer la suite » (1 à 3, contraint), `released_by`, `released_at`. Sans ligne, le temps libéré est 1 |
| `kitchen_slip_entries` | `entry_id` FK vers `order_entries` | Ligne du journal réellement imprimée sur un ticket de cuisine ou de bar : `course`, `printed_at`, `slip` `immediate`, `release` ou `sale` (contraint) |

La migration reprend comme déjà imprimées (temps 0, `immediate`) les
lignes du journal déjà transmises par un événement signé. Une ligne de
modification de prix (`PRICE_CHANGE`) n'est jamais retenue par un temps.

#### 2.9.5 Bons cadeaux (migration `063`)

Bons cadeaux à usage multiple, vendus au taux X et encaissés par le moyen
de paiement `VOUCHER_STORE`. Deux lignes système sont ajoutées à la carte,
inactives (jamais affichées sur la grille, jamais touchées par
l'export du catalogue, jamais montrées par l'éditeur de carte) :

| Table | Ligne | Contenu |
|---|---|---|
| `categories` | identifiant 990000, `external_id` `pili:system` | Inactive |
| `menu_items` | identifiant 990001, `external_id` `pili:gift-voucher` | Taux X (sur place et à emporter), `vat_category` `out_of_scope`, pas d'imprimante de cuisine, prix libre, inactif |
| `translations` | Noms du produit et de la catégorie | fr « Bon cadeau », en « Gift voucher », nl « Cadeaubon », zh « 礼品券 » |

| Table | Contenu |
|---|---|
| `gift_vouchers` | `id`, `code` (12 chiffres, unique), `face_value_cents` (> 0, contraint), `issued_on`, `expires_on`, `training` (0 ou 1), `issue_event_id` FK vers `fiscal_events` (l'événement N ou T de la vente), `issue_order_id`, `issue_line_id` (unique : une ligne, un bon), `created_at` |
| `gift_voucher_movements` | `id`, `voucher_id` FK, `kind` `issue`, `redeem` ou `cancel` (contraint), `amount_cents` signé, `fiscal_event_id` FK vers `fiscal_events`, `order_id` (nullable), `created_at`. Index `idx_gift_voucher_movements_voucher(voucher_id, id)` |
| `gift_voucher_prints` | `id`, `voucher_id` FK, `kind` `original`, `duplicate` ou `balance` (contraint), `printed_by` (nullable), `printed_at` |

Les trois tables sont en ajout seul (déclencheurs `*_no_update` et
`*_no_delete`). Le solde d'un bon est la somme de ses mouvements ; son état
(valide, épuisé, expiré, annulé) se calcule avec `expires_on` et la
présence d'un mouvement `cancel`. Un bon est créé dans la transaction
d'archive de la vente qui l'a vendu, un mouvement dans celle de la vente
qui l'a utilisé. Une vente qui vend un bon ne peut pas être facturée et
une ligne `VOUCHER_STORE` n'est jamais corrigée par une correction de
moyen de paiement.

### 2.10 `takeaway_tags` (migration `090`)

Numéro du jour d'une vente à emporter (« E-61 »), avec le nom et le
téléphone facultatifs du client. Données locales : rien n'entre dans
une requête au FDM, un ticket signé ou un export.

| Champ | Type | Description |
|---|---|---|
| `order_id` | INTEGER (PK, FK → `orders.id`) | Commande à emporter |
| `day` | TEXT | Jour d'exploitation (même jour que le Z) |
| `number` | INTEGER | Numéro du jour, 1 à 9999 (contraint) |
| `customer_name` | TEXT (nullable) | Nom du client, 60 caractères au plus (contraint) |
| `customer_phone` | TEXT (nullable) | Téléphone du client, 30 caractères au plus (contraint) ; jamais imprimé |
| `created_at` | TEXT | Horodatage |
| `contact_cleared_at` | TEXT (nullable) | Effacement du nom et du téléphone, 72 heures après `created_at` |

Index unique `idx_takeaway_tags_day_number(day, number)`.

### 2.11 `order_covers` (migration `091`)

Nombre de couverts d'une commande. Données locales, jamais signées.

| Champ | Type | Description |
|---|---|---|
| `order_id` | INTEGER (PK, FK → `orders.id`) | Commande |
| `covers` | INTEGER | 1 à 30 (contraint) |
| `set_at` | TEXT | Horodatage |

### 2.12 `favourites_top_sold`, `favourites_cache_meta` (migration `092`)

Cache de l'onglet « Favoris » de l'écran de commande, recalculé depuis
les N signés archivés. Aucune donnée fiscale n'en dépend.

`favourites_top_sold` : `rank` (INTEGER PK), `menu_item_id` (INTEGER,
sans clé étrangère), `units` (INTEGER, unités vendues).
`favourites_cache_meta` (une seule ligne, `id` = 1) : `computed_at`
(TEXT, date du calcul), `last_z_id` (INTEGER, dernier Z vu au calcul).

## 3. Tables fiscales (append-only)

### 3.1 `fiscal_events` Attention : APPEND-ONLY

**Le cœur du système fiscal.** Une ligne par événement SCE 2.0
envoyé au FDM, jamais modifiée ni supprimée après insertion.

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire auto-incrémentée |
| `event_type` | TEXT | `N`, `P`, `T`, `C`, `I`, `F`, `S`, ou `R` (contraint par CHECK) |
| `sequence_number` | INTEGER | Compteur local POS (cf. `STRATEGIE_COMPTEURS_FR.md`) |
| `order_id` | INTEGER (FK → `orders.id`, nullable) | Commande associée pour N/P/I/C ; NULL pour F/S/R |
| `pos_id` | TEXT | Identifiant POS 14 caractères (cf. spec POS v2.2) |
| `terminal_id` | TEXT | ID du terminal physique |
| `user_insz` | TEXT | INSZ de l'opérateur |
| `event_data_json` | TEXT | Payload SCE complet sérialisé en JSON |
| `fdm_response_json` | TEXT (nullable) | Réponse brute du FDM (signature, counters, footer, QR) |
| `fdm_id` | TEXT (nullable) | ID du FDM extrait de la réponse |
| `fdm_datetime` | TEXT (nullable) | `fdmDateTime` extrait |
| `event_label` | TEXT (nullable) | Label retourné par le FDM (peut différer de event_type en formation) |
| `short_signature` | TEXT (nullable) | 40 caractères hexadécimaux (SHA-1), événements N uniquement, imprimés sur le ticket |
| `qr_data` | TEXT (nullable) | URL 38 caractères pour le QR code |
| `created_at` | TEXT | Date / heure d'insertion (= clôture de la tx) |
| `archived` | INTEGER | Vestige de schéma - toujours 0, candidat à suppression |

Contrainte d'unicité : `UNIQUE(event_type, sequence_number)` -
garantit la **stricte séquentialité par type d'événement**.

### 3.2 `fiscal_counters`

Compteurs persistants par label d'événement.

| Champ | Type | Description |
|---|---|---|
| `event_label` | TEXT | Clé primaire = label SCE (`N`, `P`, `T`, `C`, `I`, `F`, `S`, `R`) |
| `current_value` | INTEGER | Dernier compteur émis pour ce label |

Modification exclusive via
`pos_fiscal::counter::FiscalCounter::next` (atomique avec l'archive,
cf. `STRATEGIE_COMPTEURS_FR.md`).

### 3.3 `z_reports`

Index des rapports Z générés. Référence le `fiscal_events` correspondant.

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `report_date` | TEXT | Date de la journée fiscale clôturée |
| `sequence_number` | INTEGER | Numéro de Z séquentiel |
| `data_json` | TEXT | Snapshot des agrégats au moment du Z |
| `fiscal_event_id` | INTEGER (FK → `fiscal_events.id`) | Lien vers l'événement R signé |
| `created_at` | TEXT | Date / heure de génération |

### 3.4 `order_entries` (migration `002`)

Journal append-only de chaque ajout, correction ou remboursement de
ligne sur une commande ouverte (conforme POS v2.2 §2 "toutes les
données d'entrée, par ordre chronologique, y compris les
corrections"). `order_lines` reste la vue consolidée
affichée/imprimée ; `order_entries` porte la trace chronologique
transmise au FDM.

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire, ordre chronologique |
| `order_id` | INTEGER (FK → `orders.id`) | Commande parente |
| `line_id` | INTEGER | Ligne d'origine référencée |
| `menu_item_id` | INTEGER | Article |
| `quantity` | INTEGER (≠ 0) | Quantité de l'entrée (négative pour correction/remboursement) |
| `unit_price_cents` | INTEGER | Prix unitaire au moment de l'entrée |
| `vat_code` | TEXT | Code TVA (contraint A/B/C/D/X) |
| `name`, `department_id`, `department_name` | TEXT | Désignation et département au moment de l'entrée |
| `kind` | TEXT | `entry`, `correction` ou `refund` (contraint) |
| `sent_event_id` | INTEGER (FK → `fiscal_events.id`, nullable) | Rempli quand l'entrée a été transmise dans un événement P ou dans le N final |
| `created_at` | TEXT | Date / heure d'ajout |

Deux triggers SQL font respecter l'append-only :

- `order_entries_no_delete` - `BEFORE DELETE`, avorte systématiquement
  (`RAISE(ABORT, ...)`).
- `order_entries_no_rewrite` - `BEFORE UPDATE` sur toutes les colonnes
  journalisées (`order_id`, `line_id`, `menu_item_id`, `quantity`,
  `unit_price_cents`, `vat_code`, `name`, `department_id`,
  `department_name`, `kind`, `created_at`), avorte systématiquement.
  Seule `sent_event_id` reste modifiable - elle passe de `NULL` à
  l'`id` de l'événement fiscal une fois l'entrée effectivement
  transmise au FDM, sans quoi elle ne serait jamais renseignable.

Index : `idx_order_entries_order(order_id, id)`.

### 3.5 `booking_periods` (migration `003`)

Persistance de la période d'ouverture (`bookingPeriodId`, POS v2.2
§2.2.2). Une période court du premier événement suivant un Z jusqu'au
Z suivant, et porte la date d'ouverture (fuseau Europe/Brussels). Voir
§III.J et §III.L de `REPONSES_MANUEL_CERT_FR.md`.

| Champ | Type | Description |
|---|---|---|
| `id` | TEXT | Clé primaire (UUID v4, générée par `commands::booking_period`) |
| `booking_date` | TEXT | Date d'ouverture, fuseau Europe/Brussels |
| `opened_at` | TEXT | Horodatage d'ouverture |
| `closed_at` | TEXT (nullable) | Horodatage de clôture (NULL = période ouverte) |
| `closing_event_id` | INTEGER (FK → `fiscal_events.id`, nullable) | Événement R qui a clôturé la période (NULL tant qu'ouverte) |

Contrainte `CHECK ((closed_at IS NULL) = (closing_event_id IS NULL))` -
les deux colonnes sont renseignées ou nulles ensemble. Au plus une
période est ouverte à la fois, via l'index unique partiel
`idx_booking_periods_one_open` sur l'expression `(closed_at IS NULL)`
filtrée `WHERE closed_at IS NULL` (deux lignes ouvertes
collisionneraient sur la même valeur d'expression). Deux triggers :

- `booking_periods_no_reopen` - `BEFORE UPDATE ... WHEN OLD.closed_at
  IS NOT NULL`, avorte toute modification d'une période déjà close
  (pas seulement sa réouverture).
- `booking_periods_no_delete` - `BEFORE DELETE`, avorte
  systématiquement.

### 3.6 `ticket_deliveries` Attention : APPEND-ONLY (partiel)

File d'envoi et journal d'audit du ticket numérique par e-mail
(migration `005`, cf. §III.H de `REPONSES_MANUEL_CERT_FR.md` et le
détail complet dans `TICKET_NUMERIQUE_FR.md`). Une ligne par ticket
dont le support choisi inclut l'e-mail (`DIGITAL` ou
`PAPER_DIGITAL`), ajoutée dans la **même transaction** que
l'événement fiscal qu'elle accompagne.

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `fiscal_event_id` | INTEGER (FK → `fiscal_events.id`) | Événement dont ce ticket est la copie numérique. **Immuable** (trigger). |
| `medium` | TEXT | `DIGITAL` (e-mail seul, papier en secours) ou `PAPER_DIGITAL` (papier toujours + e-mail en bonus). Contraint. **Immuable**. |
| `recipient` | TEXT (nullable) | Adresse e-mail en clair. `NULL` dès l'envoi réussi ou le repli papier, et au plus tard 72 h après création (purge RGPD). |
| `recipient_hint` | TEXT | Adresse masquée (ex. `j***@e***.be`), conservée indéfiniment pour la lisibilité du support/dossier. |
| `ticket_text` | TEXT | Texte du ticket, identique à ce qui s'imprime. **Immuable**. |
| `verification_url` | TEXT (nullable) | URL de vérification FDM ; NULL pour les copies (C) et tickets de formation (T), qui n'en reçoivent pas. |
| `status` | TEXT | `pending`, `sending`, `sent`, `failed`, `fallback_printed`, ou `purged`. Contraint. |
| `attempts` | INTEGER | Nombre de tentatives d'envoi effectuées |
| `next_attempt_at` | TEXT (nullable) | Prochaine échéance de réessai (recul exponentiel) |
| `provider_message_id` | TEXT (nullable) | Identifiant renvoyé par Scaleway TEM sur succès |
| `last_error` | TEXT (nullable) | Dernière erreur d'envoi |
| `fallback_printed` | INTEGER | 1 = le papier de secours a été imprimé pour ce ticket |
| `created_at` / `updated_at` | TEXT | Horodatages |

Triggers : suppression interdite, et modification interdite de
`fiscal_event_id` / `ticket_text` / `medium` (les autres colonnes,
notamment `status`, restent modifiables - c'est le cycle de vie de la
file). Index : `idx_ticket_deliveries_due(status, next_attempt_at)`
pour le worker de réessai.

### 3.7 `original_prints` Attention : APPEND-ONLY

Une ligne par événement fiscal dont l'**original** a été imprimé
(migration `006`, POS spec v2.2 §8.1 : un original n'est imprimé
qu'une seule fois). Sert de garde avant toute impression papier
d'origine (checkout, remboursement, ou rattrapage d'un envoi
numérique manqué) ; toute reproduction ultérieure passe par
l'événement C (copie).

| Champ | Type | Description |
|---|---|---|
| `fiscal_event_id` | INTEGER (FK → `fiscal_events.id`) | Clé primaire - au plus une ligne par événement |
| `printed_at` | TEXT | Horodatage de l'impression |

Triggers : suppression et modification interdites (table strictement
append-only, sans exception).

### 3.8 `users`

Utilisateurs du POS. INSZ comme clé primaire. Voir
`PROFILS_UTILISATEURS_FR.md`.

| Champ | Type | Description |
|---|---|---|
| `insz` | TEXT (11 chiffres) | Clé primaire. Numéro National Belge |
| `name` | TEXT | Nom affichable |
| `role` | TEXT | `admin`, `cashier`, ou `waiter` (contraint) |
| `pin_hash` | TEXT (nullable) | Hash bcrypt du PIN optionnel |
| `active` | INTEGER | 1 = utilisateur actif, 0 = désactivé |
| `presence_only` | INTEGER | 0 par défaut, 1 = personnel sans accès à la caisse (profil « Présence seule », `PROFILS_UTILISATEURS_FR.md` §2.4) : pas de PIN, pas de connexion, pointé par un Gérant. CHECK 0 ou 1 (migration `028`) |

### 3.8 bis `staff_shifts` (migration `009`, colonnes d'audit ajoutées par `028`)

Index local des postes de travail : une ligne par prestation, ouverte
par un événement S `WorkIn` signé et close par un S `WorkOut` signé,
dans la même transaction que l'événement. Verrouiller l'écran laisse le
poste ouvert, ce qui permet à l'écran de connexion d'afficher qui est en
service et depuis quand. Le registre fiscal reste l'événement S ; cette
table n'en est qu'un index. Elle n'est pas append-only (`ended_at` est
mis à jour).

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `user_insz` | TEXT | INSZ de l'employé (pas de clé étrangère) |
| `started_at` | TEXT (ISO 8601, UTC) | Début du poste |
| `ended_at` | TEXT (nullable) | Fin du poste ; NULL = poste ouvert |
| `started_by` | TEXT (nullable) | INSZ de la personne qui a enregistré l'arrivée : l'employé lui-même (connexion) ou le Gérant qui l'a pointé ; NULL pour les lignes d'avant la migration `028` (migration `028`) |
| `ended_by` | TEXT (nullable) | Idem pour le départ (migration `028`) |

Index : `idx_staff_shifts_open(user_insz, ended_at)`. Au plus un poste
ouvert par employé (la requête d'ouverture ne crée rien s'il en existe
un). Un événement S d'entraînement (étiquette T) n'ouvre ni ne ferme
jamais de poste : l'index ne reflète que la présence réelle.

### 3.9 `pending_signs` (migration `010`)

Requête de signature stockée **avant** son envoi au FDM, pour pouvoir
la renvoyer à l'identique si la réponse est perdue (voir
*STRATEGIE_COMPTEURS_FR.md* §5). La base est en `synchronous=FULL` : la
ligne est durable avant l'envoi.

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER PK | Identifiant |
| `event_label` | TEXT | Label de l'événement (N, R, P, ...) |
| `first_ticket_no` | INTEGER | Premier numéro de ticket de la requête |
| `ticket_count` | INTEGER | 1, ou 2 pour la paire Z chiffre d'affaires + Z utilisateur (M184) |
| `mutation` | TEXT | Mutation FDM envoyée |
| `is_training` | INTEGER | 0 ou 1 |
| `request_body` | TEXT | Octets exacts de la requête, renvoyés tels quels |
| `archive_json` | TEXT | Événements à archiver à la réponse |
| `kind` | TEXT | Opération (`sale`, `refund`, `report_z`, ...) |
| `subject` | TEXT | Objet de l'opération (commande, vente remboursée, ...) |
| `order_id` | INTEGER (nullable) | Commande concernée |
| `context_json` | TEXT | Effets métier à appliquer (commande clôturée, paiements, livraison, rapport) |
| `user_insz` | TEXT | Opérateur |
| `status` | TEXT | `open` (défaut), `signed`, `refused`, `not_sent` |
| `attempts` | INTEGER | Nombre d'envois |
| `last_error` | TEXT (nullable) | Dernière erreur |
| `fiscal_event_id` | INTEGER (FK → `fiscal_events.id`, nullable) | Événement archivé (premier événement si `ticket_count = 2`) |
| `created_at`, `resolved_at` | TEXT | Horodatages |

Index :
- `idx_pending_signs_one_open` (unique partiel, `WHERE status = 'open'`) :
  au plus une ligne ouverte à la fois.
- `idx_pending_signs_order` sur `(order_id, status)` : retrouver une
  commande dont la vente attend la réponse du FDM.

Triggers :
- `pending_signs_request_immutable` : ce qui a été envoyé (label,
  numéros, corps, événements, opération, opérateur, `created_at`) ne
  change jamais.
- `pending_signs_context_on_resolution` : `context_json` ne change
  qu'à la sortie de l'état `open` (l'adresse e-mail d'un ticket
  numérique y est alors effacée).
- `pending_signs_no_reopen` : une ligne résolue ne change plus.
- `pending_signs_no_delete` : suppression interdite. Une ligne ouverte
  ne se supprime jamais à la main : voir la procédure de dépannage de
  *MANUEL_INSTALLATION_FR.md* (§7.5).

### 3.10 Garde de période : `fiscal_events_period_open` (migration `010`)

Déclencheur `BEFORE INSERT` sur `fiscal_events` : refuse (`booking
period is closed`, code applicatif `period_closed`) l'archivage d'un
événement dont le `bookingPeriodId` désigne une période d'ouverture
déjà fermée (`booking_periods.closed_at` non nul). Un événement signé
ne peut donc pas être rattaché à un jour déjà clôturé.

## 4. Tables de facturation et Peppol (migration `040`)

Annexe *FACTURATION_PEPPOL_FR.md*. Les tables `invoices`, `invoice_sales`
et `peppol_delivery_log` sont en ajout seul ; la vue `v_invoice_journal`
est le sous-journal des factures émises de l'article 33 de l'arrêté
ministériel du 29 avril 2024.

### 4.1 `b2b_customers`

Les clients à qui une facture est adressée. Table de travail, modifiable
(la facture garde son propre instantané du client, `invoices.customer_json`).

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `vat_number` | TEXT | Numéro de TVA (unique) |
| `name`, `street`, `postal_code`, `city` | TEXT | Identité et adresse |
| `country_code` | TEXT | Pays (`BE` par défaut) |
| `peppol_status` | TEXT | Dernier résultat de la recherche Peppol : `unknown` (défaut), `registered` ou `not_registered` (contraint) |
| `peppol_checked_at` | TEXT (nullable) | Date de cette recherche |
| `created_at`, `updated_at`, `updated_by` | TEXT | Création et dernière modification |

### 4.2 `invoices` Attention : APPEND-ONLY

Une ligne par événement I signé.

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `invoice_seq` | INTEGER | Séquence continue de toutes les factures, jamais remise à zéro (unique) |
| `invoice_no` | TEXT | Numéro de facture : année d'émission et séquence (unique) |
| `fiscal_event_id` | INTEGER (FK → `fiscal_events.id`) | L'événement I archivé (unique) |
| `customer_id` | INTEGER (FK, nullable) | Le client |
| `customer_json` | TEXT | Le client tel qu'imprimé (nom, adresse, TVA), figé à la signature |
| `issue_date` | TEXT | Date d'émission |
| `total_cents` | INTEGER | Total en centimes (négatif si le remboursement l'emporte) |
| `vat_json` | TEXT | Base, TVA et total par code de TVA, en centimes |
| `created_by` | TEXT | INSZ de l'opérateur |
| `created_at` | TEXT | Date / heure |

Déclencheurs `invoices_no_update` et `invoices_no_delete`.

### 4.3 `invoice_sales` Attention : APPEND-ONLY

Les ventes (événements N) couvertes par chaque facture.

| Champ | Type | Description |
|---|---|---|
| `invoice_id` | INTEGER (FK → `invoices.id`) | La facture |
| `sale_fiscal_event_id` | INTEGER (FK → `fiscal_events.id`) | La vente ; **unique** : une vente figure sur une seule facture |
| `position` | INTEGER | Rang de la vente dans la facture (clé primaire avec `invoice_id`) |

Déclencheurs `invoice_sales_no_update` et `invoice_sales_no_delete`.

### 4.4 `peppol_deliveries`

File d'envoi et audit des factures livrées par un point d'accès Peppol.
La table est créée par la migration 1 ; la migration 40 la transforme en
file d'attente. Une ligne par facture envoyée sur Peppol (clients
belges, installation avec une section `peppol`).

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `fiscal_event_id` | INTEGER (FK) | Lien vers l'événement I correspondant |
| `invoice_no` | TEXT | Numéro de facture émetteur |
| `customer_endpoint_id` | TEXT | Identifiant Peppol du destinataire (`0208:` et le numéro d'entreprise) |
| `ap_vendor` | TEXT | Fournisseur du point d'accès (`storecove` ; `logging` en développement) |
| `ap_message_id` | TEXT (nullable) | ID retourné par le point d'accès |
| `ubl_xml` | TEXT | Document UBL 2.1 complet, pour audit |
| `ap_response_json` | TEXT (nullable) | Réponse du point d'accès |
| `status` | TEXT | `queued` (en attente ou à retenter), `accepted` (remis) ou `failed` (mis de côté) ; contraint |
| `error_msg` | TEXT (nullable) | Raison de l'échec ou de la mise de côté |
| `created_at` | TEXT | Date / heure de la mise en file |
| `accepted_at` | TEXT (nullable) | Date / heure d'acceptation par le point d'accès |
| `attempts` | INTEGER (migration `040`) | Nombre de tentatives |
| `next_attempt_at` | TEXT (nullable, migration `040`) | Prochaine tentative |
| `last_attempt_at` | TEXT (nullable, migration `040`) | Dernière tentative |
| `parked_at` | TEXT (nullable, migration `040`) | Mis de côté |
| `lookup_status` | TEXT (migration `040`) | Résultat de la recherche du destinataire : `unknown`, `registered` ou `not_registered` |

Index : `idx_peppol_deliveries_invoice(invoice_no)` et
`idx_peppol_deliveries_queue(next_attempt_at)` (partiel, `WHERE status = 'queued'`).

### 4.5 `peppol_delivery_log` Attention : APPEND-ONLY

Chaque tentative d'envoi, quel que soit son résultat.

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `delivery_id` | INTEGER (FK → `peppol_deliveries.id`) | L'envoi |
| `attempt` | INTEGER | Numéro de la tentative |
| `outcome` | TEXT | Résultat |
| `http_status` | INTEGER (nullable) | Code HTTP |
| `detail` | TEXT (nullable) | Détail |
| `at` | TEXT | Date / heure |

Déclencheurs `peppol_delivery_log_no_update` et `peppol_delivery_log_no_delete`.

### 4.6 Vue `v_invoice_journal`

Une ligne par facture, dans l'ordre de la séquence : `invoice_no`,
`issue_date`, `customer_vat_number`, `customer_name`, base et TVA des
codes A, B et C (`base_a_cents`, `vat_a_cents`, ...), base D et X, total,
`fdm_id`, `event_label`, `fdm_datetime`, `event_sequence` (numéro d'ordre
de l'événement I) et `peppol_status` (état du dernier envoi). La requête
d'audit est dans *FACTURATION_PEPPOL_FR.md* §5.

## 5. Tables des commandes en ligne (migrations 20 à 25 et 94)

Présentes sur toute installation ; écrites seulement quand les
commandes en ligne sont activées pour l'installation
(`COMMANDES_EN_LIGNE_FR.md` §2), sauf le journal de l'interrupteur.
Les commandes arrivent par pili-api, le serveur Pili ; la caisse ne
parle ni à HubRise ni à une plateforme. Plusieurs tables gardent le
préfixe `hubrise_` de leur première version.

### 5.1 `webshop_orders`

Une ligne par commande en ligne, à côté de sa ligne `orders`.

| Colonne | Type | Description |
|---|---|---|
| `order_id` | INTEGER PK | Référence `orders(id)` |
| `hubrise_order_id` | TEXT UNIQUE | Identifiant pili-api de la commande (nom historique) : clé de rapprochement des lectures et des statuts envoyés |
| `fiscal_reference` | TEXT (nullable, migration `094`) | `reference` du `costCenter` de toutes les signatures de la commande quand elle diffère de `hubrise_order_id` : une commande reçue par HubRise avant le passage à pili-api garde son identifiant HubRise, si bien que son N (et un N de remboursement) porte la référence de son P (FAQ Q211/Q212). NULL : la référence est `hubrise_order_id` |
| `channel` / `channel_kind` | TEXT | Canal (par exemple `deliveroo`) ; `platform` ou `webshop` |
| `service_type` | TEXT | `delivery`, `collection` ou `eat_in` |
| `payment_mode` / `payment_type` | TEXT | `prepaid` ou `unpaid` ; `APP` ou `ONLINE` pour une commande payée |
| `fiscal_state` | TEXT | `pending`, `signing`, `signed_p`, `signed_n`, `voided`, `rejected`, `refund_pending`, `cancel_pending`, `refunded`, `closed` |
| `resolution` | TEXT | `ok` ou `needs_review` (« à vérifier ») |
| `attention_json` / `warnings_json` | TEXT (JSON) | Raisons du contrôle, avertissements |
| `lines_json` | TEXT (JSON) | Lignes à signer, rapprochées du menu |
| `p_event_id` / `n_event_id` / `refund_event_id` | INTEGER | Référencent `fiscal_events(id)` |
| `accepted_by` / `accepted_at` | TEXT | INSZ de l'employé qui a accepté, date |
| `resolved_at` | TEXT (défaut `datetime('now')`) | Date du dernier rapprochement de la commande avec le menu de la caisse ; réécrit à chaque nouveau rapprochement tant que `fiscal_state` = `pending` |

Index : `idx_webshop_orders_state(fiscal_state, resolution)`.

### 5.2 `hubrise_channels`, `hubrise_cash_payment_refs`

`hubrise_channels` associe un canal à son type (`platform` /
`webshop`), au type de paiement FDM d'une commande payée (`APP` /
`ONLINE`) et au traitement de ses frais (`charge_policy` : `include`
ou `exclude`). La migration 24 avait mis `exclude` pour les
plateformes ; la migration 94 remet `include` pour tous les canaux
connus et ajoute le canal `other` (plateforme, `APP`) : les frais
propres à la plateforme (`kept_by_restaurant: false`) sont écartés par
la caisse à la réception (`crates/pos-pili-api/src/convert.rs`) et
n'atteignent jamais ce réglage. Un canal ajouté à la main par un Gérant
commence en `exclude` (« Frais exclus »). `hubrise_cash_payment_refs` liste
les références de paiement qui désignent des espèces.

### 5.3 `order_price_changes` (ajout seul)

Remises d'une commande en ligne, envoyées au FDM comme `priceChanges`
(spécification POS v2.2). Une ligne par remise et par ligne du
journal (`entry_id` référence `order_entries(id)`) : `change_id`,
`name`, `scope` (`LINE` / `EVENT`), `change_type` (`PUBLIC` /
`INTERNAL`), `amount_cents`. `line_id` est l'identifiant de la ligne
d'`order_lines` concernée (sans clé étrangère) ; `grouping_id` (> 0)
regroupe une remise appliquée à plusieurs lignes à la fois, les remises
successives l'incrémentant (FAQ producteurs Q304). Index
`idx_order_price_changes_order(order_id, entry_id)`. Déclencheurs
refusant `UPDATE` et `DELETE`.

### 5.3 bis `till_discounts` (ajout seul, migration `030`)

Journal local des remises saisies à la caisse par un Gérant (ce qui ne
part jamais au FDM : le motif). Une ligne par pose (`action` = `apply`)
ou par retrait (`remove`) : `order_id`, `line_id` (NULL pour une remise
de commande), `kind` (`percent` / `amount` / `free`, NULL au retrait),
`value`, `amount_cents` (négatif à la pose), `change_id`, `grouping_id`,
`reason_code`, `reason_text` (facultatif), `manager_insz` (le Gérant qui
a confirmé par son PIN) et `created_at`. Index
`idx_till_discounts_order(order_id, id)`. Déclencheurs refusant `UPDATE`
et `DELETE`. La migration ajoute aussi `order_entries.till_op`
(`price_change` ou NULL) qui marque les lignes du journal portant une
remise de caisse, non modifiable une fois posée. Les montants signés
sont dans `order_price_changes` (§5.3) avec les identifiants
`TILL-DISCOUNT`, `TILL-FREE` et `TILL-FREE-LINE`. La migration 93
ajoute `pin_reused` (INTEGER, 0 ou 1, défaut 0) : 1 quand la remise a
été posée sans retaper le PIN, sous l'autorisation de 2 minutes du même
Gérant sur la même commande.

### 5.4 `integration_switches`, `integration_switch_log` (ajout seul)

`integration_switches` : état de l'interrupteur des commandes en ligne (`name` = `hubrise`, nom historique ;
`enabled`, `config_value` = valeur de `pos.json` au dernier démarrage,
`changed_at`, `changed_by`). `integration_switch_log` : chaque
changement (`enabled`, `source` = `config` ou `admin`, `changed_by` =
INSZ du Gérant, `changed_at`). Déclencheurs refusant `UPDATE` et
`DELETE`.

### 5.5 Liaison pili-api (migration `094`)

**`pili_api_sync`** (une seule ligne, `id` = 1) : curseur de lecture
des commandes et état de la liaison avec pili-api. Aucun jeton : le
jeton d'accès est un fichier (`pili_api.token_file` de `pos.json`,
voir `SECURITE_BD_FR.md` §6).

| Colonne | Type | Description |
|---|---|---|
| `id` | INTEGER PK | Toujours 1 (contrainte) |
| `order_seq` | INTEGER (défaut 0) | Curseur : dernier `seq` lu et enregistré |
| `last_ok_at` | TEXT (nullable) | Dernier échange réussi avec pili-api (lecture des commandes, envoi d'un statut ou de l'état « épuisé ») |
| `last_error` | TEXT (nullable) | Dernière erreur d'un de ces échanges ; effacée au prochain échange réussi |
| `auth_error_at` | TEXT (nullable) | Date du dernier refus du jeton (401) |
| `catalog_exported_at` | TEXT (nullable) | Dernier export du catalogue réussi |
| `catalog_version` | TEXT (nullable) | Version rendue par pili-api au dernier export |
| `catalog_export_error` | TEXT (nullable) | Erreur du dernier export manqué |

**`pili_api_failed_orders`** : commande envoyée par pili-api que la
caisse ne peut pas lire, ou qu'elle refuse telle quelle (la même commande
HubRise déjà détenue sous un autre identifiant pili-api), gardée avec sa
raison pour que le curseur avance et qu'une personne la regarde. Jamais
signée. Une erreur locale (base de données) n'y mène pas : la page de
commandes est annulée en entier, le curseur ne bouge pas et la même page
est relue au passage suivant. Le nombre de lignes est affiché dans l'état
des commandes en ligne.

| Colonne | Type | Description |
|---|---|---|
| `id` | INTEGER PK | Identifiant |
| `external_id` | TEXT (nullable) | `id` de la commande, s'il est lisible |
| `seq` | INTEGER (nullable) | `seq` de la commande, s'il est lisible |
| `error` | TEXT | Raison du refus |
| `raw_json` | TEXT | Commande telle que reçue |
| `failed_at` | TEXT (défaut `datetime('now')`) | Date |

**`hubrise_outbox`** : changements de statut et d'heure des commandes
en ligne à envoyer à pili-api (`PATCH /orders/{id}`), dans l'ordre par
commande. Nom historique.

| Colonne | Type | Description |
|---|---|---|
| `id` | INTEGER PK | Identifiant ; la clé d'idempotence envoyée est `pili-pos-<id>` |
| `order_id` | INTEGER | Commande de la caisse |
| `body_json` | TEXT | Corps du message |
| `created_at` | TEXT | Mise en file |
| `attempts` / `last_attempt_at` | INTEGER / TEXT | Tentatives d'envoi |
| `sent_at` | TEXT (nullable) | Envoi réussi (NULL = en file) |
| `error_msg` | TEXT (nullable) | Dernière erreur, ou raison de la mise de côté |
| `kind` | TEXT (migration `020`) | `patch_order` ; `create_order` (défaut de la colonne) ne désigne que les échos de ventes laissés par une version antérieure, jamais envoyés ; contraint |
| `hubrise_order_id` | TEXT (nullable, migration `020`) | Identifiant pili-api de la commande visée par un `patch_order` (nom historique) |
| `private_ref` | TEXT (nullable, migration `020`) | Référence privée des anciens échos de ventes |
| `next_attempt_at` / `parked_at` | TEXT (nullable, migration `020`) | Prochaine tentative ; mis de côté |

Index : `idx_hubrise_outbox_pending(created_at) WHERE sent_at IS NULL` ;
`idx_hubrise_outbox_private_ref(private_ref)` (unique, partiel) ;
`idx_hubrise_outbox_order(hubrise_order_id, id) WHERE sent_at IS NULL`.

Les ventes de la caisse ne sont plus mises en file. La migration 94 met
de côté (`parked_at`, `error_msg` « HubRise link removed (migration
94) ») tout ce qui attendait encore l'ancienne liaison HubRise ; rien de
cela n'est envoyé.

**Tables de l'ancienne liaison directe, vides ou figées.**
`hubrise_connection` (une ligne au plus, `id` = 1 : `access_token`,
`account_id` / `account_name`, `location_id` / `location_name`,
`catalog_id` / `catalog_name`, `customer_list_id` /
`customer_list_name`, `scope`, `base_url`, `connected_at`,
`last_poll_at`, `last_event_cursor`, `last_catalog_sync_at`,
`auth_error_at`, `last_error`, `callback_registered_at`) est vidée par
la migration 94 et n'est plus écrite : aucun jeton HubRise ne reste
dans la base. `hubrise_events` (`id`, `resource_type`, `event_type`,
`payload_json`, `received_at`, `processed_at`, `error_msg`, `attempts`,
`parked_at` ; index `idx_hubrise_events_pending`) n'est plus écrite ;
les lignes d'une ancienne version y restent telles quelles.

### 5.6 `catalog_sync_state` (migration `021`)

Une ligne par source d'un ancien import de catalogue. Le menu est
celui de la caisse : aucun catalogue externe ne le remplace ni ne le
verrouille plus (les changements du tableau de bord pili-api passent
champ par champ, §5.7). La
migration 94 remet `manages_menu` à 0 et vide `hash` et `catalog_json`
pour la source `hubrise` ; le menu reste tel qu'à la dernière
synchronisation, modifiable à la caisse.

| Colonne | Type | Description |
|---|---|---|
| `source` | TEXT PK | Source de l'ancien import (ex. `hubrise`) |
| `manages_menu` | INTEGER | Ancien verrou de l'édition locale ; 0 après la migration 94 |
| `hash` | TEXT (nullable) | Empreinte du dernier catalogue importé |
| `applied_at` / `rejected_at` | TEXT (nullable) | Dernier catalogue appliqué ; dernier refusé |
| `issues_json` | TEXT (nullable) | Problèmes relevés au dernier refus |
| `catalog_json` | TEXT (nullable) | Catalogue brut en attente d'adoption ; vidé par la migration 94 |

La migration 21 ajoute aussi `categories.hidden`, `menu_items.kind`,
`menu_items.on_pos`, `modifier_groups.active` / `sort_order` et
`modifiers.active` (§1.3 à 1.6). L'historique fiscal est figé dans
`order_lines` et `order_entries`.

### 5.7 Synchronisation de la carte (migrations `095` à `100`)

`crates/pos-db/src/schema_menu_sync.rs`, présentes sur toute installation
(pas de fonctionnalité de compilation). `catalog_changes` (`origin = 'pos'`),
`catalog_change_state` et `catalog_field_clock` sont écrites à chaque
enregistrement de l'éditeur de carte et à chaque saisie d'allergènes, sur
toute installation, avec ou sans la section `pili_api` ; elles ne sont
**envoyées** à pili-api qu'avec cette section (*COMMANDES_EN_LIGNE_FR.md*
§8). Les changements reçus (`origin = 'dashboard'`), `catalog_known_keys`,
`catalog_sync_cursor`, `catalog_sent_exports`, `catalog_pending_keys` et
`catalog_publish_requests` ne sont écrits que par la synchronisation (ou,
pour `catalog_publish_requests`, par la demande de publication d'un Gérant
qui la suit), donc avec la section `pili_api`. Données de carte locales,
jamais fiscales : aucune n'est lue par la signature, un ticket ou un
rapport.

**`catalog_changes`** Attention : APPEND-ONLY. Journal des changements de
la carte, un champ d'un élément par ligne : ceux faits à la caisse
(`origin = 'pos'`, écrits dans la transaction de la modification) et ceux
reçus du tableau de bord (`origin = 'dashboard'`).

| Colonne | Type | Description |
|---|---|---|
| `id` | INTEGER PK | Identifiant |
| `change_id` | TEXT NOT NULL UNIQUE | Identifiant du changement (UUID), clé d'idempotence envoyée à pili-api |
| `origin` | TEXT NOT NULL | `pos` ou `dashboard` (contrainte) |
| `author` | TEXT NOT NULL | Auteur : nom (`users.name`) du Gérant qui a enregistré la modification à la caisse, sur toute installation ; ou auteur donné par le tableau de bord (texte libre de pili-api) |
| `entity` | TEXT NOT NULL | `category`, `item`, `group`, `option` (contrainte) |
| `key` | TEXT NOT NULL | Clé stable de l'élément (`pos-i<id>`, identifiant externe, `d-<uuid>`) |
| `field` | TEXT NOT NULL | Champ (`price_cents`, `vat_eat_in`, `names.fr`, `allergens`...), ou `_create` pour un élément neuf |
| `value_json` | TEXT NOT NULL | Nouvelle valeur en JSON |
| `changed_at` | TEXT NOT NULL | Date de la modification, avec son décalage horaire |
| `recorded_at` | TEXT (défaut l'instant, UTC) | Date d'inscription dans la base |

Index : `idx_catalog_changes_field(entity, key, field)`,
`idx_catalog_changes_origin(origin)` (migration 96). Déclencheurs :
`catalog_changes_no_replace` (refuse une insertion sur un `change_id` ou un
`id` existant, donc aussi `INSERT OR REPLACE`), `catalog_changes_no_update`,
`catalog_changes_no_delete`.

**`catalog_change_state`** : l'état d'un changement, une ligne par
`change_id`.

| Colonne | Type | Description |
|---|---|---|
| `change_id` | TEXT PK (FK → `catalog_changes.change_id`) | Changement |
| `state` | TEXT (défaut `pending`) | `pending`, `applied`, `superseded`, `invalid`, `baseline` (porté par la première carte envoyée), `carried` (porté par un `_create` ultérieur) ; contrainte |
| `remote_version` | INTEGER (nullable) | Version donnée par pili-api |
| `message` | TEXT (nullable) | Motif d'un refus |
| `attempts` / `last_attempt_at` | INTEGER / TEXT | Tentatives d'envoi |
| `settled_at` | TEXT (nullable) | Date de l'état final |
| `retry_at` | TEXT (nullable, migration 99) | Plus utilisé depuis l'étape 6b (migration 100) : la colonne reste, rien ne l'écrit ni ne la lit |
| `held_reason` | TEXT (nullable, migration 100) | Changement `pending` mis de côté : `manual_link` (pili-api a répondu `held`, ou la caisse le retient elle-même avant l'envoi parce qu'il touche une clé en attente de liaison manuelle ou un élément sous elle) ; NULL sinon |
| `held_entity` / `held_key` | TEXT (nullable, migration 100) | Élément et clé en attente dont le changement dépend ; le changement repart, même `change_id` et même `changed_at`, quand cette clé n'est plus en attente |

Index : `idx_catalog_change_state_state(state)`. Déclencheurs :
`catalog_change_state_starts_pending` (une ligne naît `pending`, une seule
fois), `catalog_change_state_final` (un état final ne change plus),
`catalog_change_state_no_delete`.

**`catalog_field_clock`** : par champ, la dernière modification qui l'a
fixé (`entity`, `key`, `field` en clé primaire ; `changed_at`,
`change_id`, `origin`). Sert à la règle « la dernière modification
l'emporte ». Cache du journal, réécrit sur place.

**`catalog_known_keys`** : les clés que pili-api connaît (`entity`, `key`
en clé primaire ; `known_at`). Le premier changement d'une clé inconnue
part comme `_create` de l'élément entier.

**`catalog_sync_cursor`** (une seule ligne, `id` = 1) : état de la
synchronisation.

| Colonne | Type | Description |
|---|---|---|
| `id` | INTEGER PK | Toujours 1 (contrainte) |
| `changes_version` | INTEGER (nullable) | Curseur du flux du tableau de bord ; NULL avant la première synchronisation |
| `baseline` | TEXT (défaut `none`) | Première synchronisation : `none`, `done`, `pending_pull` (carte de pili-api à fusionner d'abord) ; contrainte |
| `baseline_at` | TEXT (nullable) | Date de la première synchronisation |
| `failures` / `next_attempt_at` | INTEGER / TEXT | Échecs consécutifs de l'envoi et prochaine tentative |
| `last_error` / `last_error_code` | TEXT (nullable ; code : migration 97) | Dernière erreur de l'envoi et sa nature (`unreachable`, `refused`, `held`, `failed`) |
| `last_push_at` | TEXT (nullable) | Dernier envoi réussi |
| `sent_catalog` / `sent_mark` / `sent_at` | TEXT / INTEGER / TEXT (nullable) | Première carte envoyée, en attente de réponse |
| `last_pull_at` / `pull_error` / `pull_error_code` | TEXT (nullable ; migrations 96 et 97) | Dernière réception réussie, dernière erreur de réception et sa nature |
| `sent_export_id` / `sent_sha256` | TEXT (nullable, migration 98) | `export_id` et empreinte SHA-256 de la première carte envoyée |
| `reset_epoch` | INTEGER (défaut 0, migration 99) | Nombre de remises à zéro du flux (pili-api restauré) |
| `pending_keys_at` | TEXT (nullable, migration 100) | Dernière lecture de la liste des clés en attente (`pending_keys` de `GET /catalog`) |
| `restoring` | INTEGER (défaut 0, migration 100) | 1 pendant la fusion qui suit une remise à zéro du flux : chaque champ local plus récent est renvoyé, quel qu'en soit l'auteur |

**`catalog_sent_exports`** (migration 99) : chaque carte envoyée
(`PUT /catalog`) tant que la première synchronisation n'est pas faite,
pour reconnaître une réponse perdue ; vidée une fois la première
synchronisation faite.

| Colonne | Type | Description |
|---|---|---|
| `id` | INTEGER PK | Identifiant |
| `export_id` | TEXT UNIQUE (nullable) | Identifiant de l'envoi (UUID) |
| `sha256` | TEXT (nullable) | Empreinte des octets de la carte envoyée |
| `catalog` | TEXT NOT NULL | Carte envoyée |
| `mark` | INTEGER NOT NULL | Dernier changement du journal lu pour la composer |
| `sent_at` | TEXT NOT NULL | Date de l'envoi |

**`catalog_pending_keys`** (migration 100) : les clés de la caisse que
pili-api donne dans `pending_keys` (réponse de la première carte envoyée,
`GET /catalog`), en attente d'une liaison manuelle par le propriétaire
dans le tableau de bord. Cache, remplacé à chaque lecture de la liste ;
une clé en sort quand un changement d'elle arrive dans le flux, quand un
changement d'elle est appliqué ou dépassé, ou quand une liste plus
récente ne la contient plus.

| Colonne | Type | Description |
|---|---|---|
| `entity` / `key` | TEXT NOT NULL (clé primaire) | Élément (`category`, `item`, `group`, `option` ; contrainte) et sa clé |
| `reason` | TEXT NOT NULL (défaut `manual_link`) | Motif donné par pili-api |
| `message` | TEXT (nullable) | Message de pili-api |
| `listed_at` | TEXT NOT NULL (défaut l'instant, UTC) | Date d'inscription |

**`catalog_publish_requests`** (migration 100) : chaque publication de la
carte fusionnée vers les plateformes demandée par un Gérant
(`POST /catalog/publish`, après un passage de synchronisation complet
demandé par « Synchroniser le menu » ou « Exporter le catalogue »). Une
ligne par demande, mise à jour à chaque nouvel état ; jamais supprimée.

| Colonne | Type | Description |
|---|---|---|
| `id` | INTEGER PK | Identifiant |
| `request_id` | TEXT NOT NULL UNIQUE | Identifiant de la demande (UUID), écrit avant l'envoi ; renvoyé tel quel seulement pour une demande restée sans réponse, dans les 24 heures |
| `requested_by` | TEXT NOT NULL | Nom du Gérant qui a demandé (le dernier, pour une demande renvoyée) |
| `requested_at` | TEXT NOT NULL (défaut l'instant, UTC) | Date de la demande |
| `state` | TEXT NOT NULL (défaut `sending`) | `sending` (pas encore de réponse), `queued`, `held`, `published`, `failed` ; contrainte |
| `publish_id` / `reason` / `changes_version` | TEXT / TEXT / INTEGER (nullable) | Réponse de pili-api : identifiant de la publication, motif (`held`, `failed`), version du flux publiée |
| `server_requested_at` / `published_at` | TEXT (nullable) | Dates données par pili-api |
| `error` / `error_code` | TEXT (nullable) | Dernière erreur de l'envoi ou de la relecture et sa nature |
| `checked_at` | TEXT (nullable) | Date de la dernière réponse ou erreur |

Déclencheur : `catalog_publish_requests_no_delete`.

Une modification reçue du tableau de bord est écrite dans `categories`,
`menu_items`, `modifier_groups`, `modifiers` et `translations` par les
requêtes de l'éditeur, avec sa ligne dans `menu_change_log` (§2.8) ou
`allergen_change_log` (§2.9.3, source `catalog`). Le `changed_by` de ces
lignes est l'un de :

- `pili-api:<auteur>` : une modification du tableau de bord, `<auteur>`
  étant le texte libre donné par pili-api (60 caractères gardés) ;
- `pili-api:pili-api` : la valeur gagnante qu'une réponse de pili-api à
  un envoi de la caisse rapporte ;
- `pili-api:pili-api snapshot` : la fusion de la carte que pili-api
  détenait déjà (première synchronisation, ou remise à zéro de son flux).

Aucun contrôle de droits de la caisse ne s'applique à ces écritures :
elles sont autorisées par le compte du restaurant sur le tableau de bord
pili-api (*EDITEUR_CARTE_FR.md* §4 bis). Aucune
de ces tables n'est référencée par `order_lines`, `order_entries` ou
`fiscal_events`, qui gardent leur propre instantané.

### 5.8 `hubrise_inventory_sync` (migration `041`)

État « épuisé » d'un produit à transmettre à pili-api (`PUT /inventory` ;
seulement si les commandes en ligne sont activées et si le produit a une
clé de catalogue ; voir *PRODUIT_EPUISE_FR.md* §4). Une ligne par
produit. Nom historique.

| Champ | Type | Description |
|---|---|---|
| `menu_item_id` | INTEGER (PK, FK → `menu_items.id`) | Produit |
| `sku_ref` | TEXT | Clé du produit dans le catalogue exporté (`key` envoyée) |
| `dirty` | INTEGER | 1 = à transmettre |
| `version` | INTEGER | Compte les changements : un changement fait pendant un envoi n'est pas perdu |
| `attempts`, `next_attempt_at`, `last_attempt_at`, `parked_at`, `error_msg` | | File de nouvelles tentatives, comme `hubrise_outbox` |
| `synced_at` | TEXT (nullable) | Dernier envoi réussi |

Index : `idx_hubrise_inventory_sync_dirty(dirty)` (partiel, `WHERE dirty = 1`).

## 5 ter. Vente au poids (migration `080`)

Colonnes : `menu_items.sold_by_weight` (1 = `price_cents` est le prix au kilo) et `menu_items.scale_tare_grams` (tare fixe,
0 à 9999 g, facultative) ; `order_lines.weight_grams` et `order_lines.weighed_amount_cents`, copiées dans `order_entries`
et jamais réécrites (`order_entries_weight_fixed`). Vides sur une ligne vendue à la pièce. `fiscal_events` ne change pas.

### 5 ter.1 `scale_weighings` Attention : APPEND-ONLY

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `line_id` | INTEGER | Ligne de commande, sans clé étrangère : une ligne retirée s'efface, sa pesée reste |
| `order_id` | INTEGER FK | Commande |
| `weight_grams` | INTEGER | Poids renvoyé par la balance, positif |
| `unit_price_cents` | INTEGER | Prix au kilo renvoyé |
| `amount_cents` | INTEGER | Montant renvoyé |
| `tare_grams` | INTEGER (nullable) | Tare envoyée |
| `operator_insz` | TEXT | Opérateur |
| `created_at` | TEXT | Horodatage |

### 5 ter.2 `scale_check_log` Attention : APPEND-ONLY

| Champ | Type | Description |
|---|---|---|
| `id` | INTEGER | Clé primaire |
| `event` | TEXT | `requested`, `answered`, `passed`, `refused`, `no_values` (contraint) |
| `detail` | TEXT (nullable) | Précision de l'étape |
| `created_at` | TEXT | Horodatage |

### 5 ter.3 `bowl_option_lines` (migration `081`)

Option payante d'un bol pesé, vendue à la pièce sur sa propre ligne
(FAQ Q201 b) et reliée à son bol pour les écrans, le bon de cuisine et
le remboursement. Données locales, jamais dans un message au FDM ; la
ligne part avec sa ligne d'option quand celle-ci est retirée d'une
commande ouverte.

| Champ | Type | Description |
|---|---|---|
| `line_id` | INTEGER (PK) | Ligne d'option (`order_lines`, sans clé étrangère) |
| `bowl_line_id` | INTEGER | Ligne du bol (`order_lines`, sans clé étrangère) ; différente de `line_id` (contraint) |
| `order_id` | INTEGER (FK → `orders.id`) | Commande |

Index `idx_bowl_option_lines_bowl(bowl_line_id)`.

## 6. Migrations

Système de migrations versionné dans
`crates/pos-db/src/migrate.rs`. À la version actuelle, **quarante-deux
migrations** existent (1 à 11, 20 à 28, 30 et 31, 40 à 42, 60 à 63, 70, 80 et 81, puis 90 à 99 ; 12 à 19 sont réservées aux
correctifs du moteur certifié), appliquées dans l'ordre et consignées dans la
table `_migrations_applied` (`version`, `name`, `applied_at`) :

| Version | Nom | Contenu |
|---|---|---|
| 1 | `initial-schema` | Crée l'ensemble des tables listées au §§1-5 ci-dessus. |
| 2 | `catalogue-fiscal-fields` | Ajoute `vat_code_takeaway` et `open_price` sur `menu_items`, `department_id`/`department_name` sur `order_lines`, et la table `order_entries` avec ses triggers (§3.4). |
| 3 | `booking-periods` | Ajoute la table `booking_periods` avec ses triggers et son index (§3.5). |
| 4 | `fiscal-archive-append-only` | Ajoute les triggers interdisant `DELETE`/`UPDATE` sur `fiscal_events` et `z_reports` (§3.1, §3.3). |
| 5 | `ticket-deliveries` | Ajoute la table `ticket_deliveries` (§3.6, ticket numérique par e-mail). |
| 6 | `original-prints` | Ajoute la table `original_prints` (§3.7, impression unique de l'original). |
| 7 | `german-language` | Insère `de` (Deutsch) dans `languages`, pour qu'un catalogue en région de langue allemande puisse porter des désignations en allemand (§1.1). |
| 8 | `meal-voucher-payments` | Autorise le moyen de paiement `meal_voucher` dans `payments` (table reconstruite avec ses lignes, SQLite ne modifiant pas un CHECK). |
| 9 | `shifts-and-pre-bill` | Ajoute `staff_shifts` (index local des prestations ouvertes par un S WorkIn) et `orders.pre_bill_at`. |
| 10 | `pending-signs` | Ajoute `pending_signs` (requêtes de signature stockées avant envoi, §3.9) et le déclencheur `fiscal_events_period_open` (§3.10). |
| 11 | `table-plan` | Ajoute `table_plan`, `table_plan_log` et ses déclencheurs (§2.4, plan de salle). |
| 20 | `hubrise-transport` | Colonnes de nouvelle tentative et d'erreur sur `hubrise_connection`, `hubrise_events`, `hubrise_outbox` (§5.5). |
| 21 | `catalog-sync` | Ancien menu reflet d'un catalogue externe, `catalog_sync_state` (§5.6). |
| 22 | `webshop-orders` | `webshop_orders`, `hubrise_channels`, `hubrise_cash_payment_refs` (§5.1, §5.2). |
| 23 | `price-changes` | `order_price_changes` et ses déclencheurs (§5.3). |
| 24 | `platform-charges` | Frais des plateformes exclus par défaut (§5.2) ; remis à `include` par la migration 94. |
| 25 | `integration-switch` | `integration_switches`, `integration_switch_log` et ses déclencheurs (§5.4). |
| 26 | `product-codes` | Colonne `code` de `menu_items` (code de menu affiché, sans effet fiscal). |
| 27 | `eft-payments` | `eft_payments`, ses index et ses six déclencheurs (§2.5, terminal de paiement relié). |
| 28 | `presence-registration` | Colonne `users.presence_only` (profil « Présence seule », §3.8) et colonnes d'audit `staff_shifts.started_by` / `ended_by` (§3.8 bis) : le Gérant qui pointe un autre employé. Non conditionnée par une fonctionnalité de compilation. |
| 30 | `till-discounts` | `till_discounts`, ses déclencheurs et la colonne `order_entries.till_op` (§5.3 bis). |
| 31 | `kitchen-notes` | Colonnes `kitchen_note` et `kitchen_note_printed` de `order_lines` (§2.2), notes de cuisine locales. |
| 40 | `invoicing` | `b2b_customers`, `invoices`, `invoice_sales`, colonnes de file de `peppol_deliveries`, `peppol_delivery_log`, vue `v_invoice_journal` (§4). |
| 41 | `sold-out` | `menu_item_sold_out`, `sold_out_log`, `hubrise_inventory_sync` (§2.7, §5.8). |
| 42 | `menu-editor` | `menu_change_log` et ses déclencheurs (§2.8). |
| 60 | `owner-settings-alerts` | `owner_settings`, `owner_settings_log`, `owner_alert_log` et leurs déclencheurs (§2.9.1, §2.9.2). |
| 61 | `allergens` | `menu_item_allergens`, `modifier_allergens`, `allergen_declarations`, `allergen_change_log` et ses déclencheurs (§2.9.3). |
| 62 | `courses` | `order_line_courses`, `order_course_releases`, `kitchen_slip_entries` (§2.9.4), données de cuisine sans effet fiscal. |
| 63 | `gift-vouchers` | Catégorie et produit système, `gift_vouchers`, `gift_voucher_movements`, `gift_voucher_prints` et leurs déclencheurs (§2.9.5). |
| 70 | `staff-badges` | Les quatre tables des badges du personnel : `badge_settings`, `staff_badges`, `badge_log`, `badge_scans`, leurs index uniques partiels et leurs six déclencheurs (§2.6). Pas de colonne ajoutée aux tables existantes. Non conditionnée par une fonctionnalité de compilation : les tables existent sur toute installation et ne sont écrites que si le Gérant active le lecteur de badges. |
| 80 | `sale-by-weight` | Colonnes de la vente au poids, `scale_weighings`, `scale_check_log` et leurs déclencheurs, `owner_alert_log` reconstruite pour accepter `scale` (§5 ter). |
| 81 | `bowl-options` | `bowl_option_lines` et son index (§5 ter.3) : l'option payante d'un bol pesé. Données locales. |
| 90 | `takeaway-tags` | `takeaway_tags` et son index unique `(day, number)` (§2.10). Données locales. |
| 91 | `table-zones-covers` | Colonne `zone_names` de `table_plan` et `table_plan_log` (§2.4), table `order_covers` (§2.11). Données locales. |
| 92 | `favourites-cache` | `favourites_top_sold`, `favourites_cache_meta` (§2.12). Cache local. |
| 93 | `till-discount-pin-reuse` | Colonne `till_discounts.pin_reused` (§5.3 bis). |
| 94 | `pili-api` | `pili_api_sync`, `pili_api_failed_orders`, colonne `webshop_orders.fiscal_reference` (§5.1) ; frais des canaux remis à `include`, canal `other` ; met de côté ce qui attendait l'ancienne liaison HubRise dans `hubrise_outbox`, libère le menu (`catalog_sync_state`) et vide `hubrise_connection` (§5.2, §5.5, §5.6). |
| 95 | `catalog-changes` | `catalog_changes`, `catalog_change_state` et leurs déclencheurs, `catalog_field_clock`, `catalog_known_keys`, `catalog_sync_cursor` (§5.7). Données locales. |
| 96 | `catalog-pull` | Colonnes `last_pull_at`, `pull_error` de `catalog_sync_cursor`, index `idx_catalog_changes_origin` (§5.7). |
| 97 | `catalog-error-codes` | Colonnes `last_error_code`, `pull_error_code` de `catalog_sync_cursor` (§5.7). |
| 98 | `catalog-export-id` | Colonnes `sent_export_id`, `sent_sha256` de `catalog_sync_cursor` (§5.7). |
| 99 | `catalog-sent-exports` | `catalog_sent_exports` (reprend la carte déjà envoyée d'une base antérieure), colonnes `catalog_sync_cursor.reset_epoch` et `catalog_change_state.retry_at` (plus utilisée depuis l'étape 6b) (§5.7). |
| 100 | `catalog-holds-publish` | `catalog_pending_keys`, colonnes `held_reason`, `held_entity`, `held_key` de `catalog_change_state`, colonnes `pending_keys_at`, `restoring` de `catalog_sync_cursor`, `catalog_publish_requests` et son déclencheur `catalog_publish_requests_no_delete` (§5.7). Données locales. |

Chaque migration s'exécute dans sa propre transaction `BEGIN
IMMEDIATE` ; un échec entraîne un `ROLLBACK` complet de cette
migration sans toucher les précédentes déjà consignées.

Les bases "legacy" créées avant la versification sont automatiquement
annotées comme `v1 (backfilled)`.

## 7. Méthode d'export pour audit

Voir `FEUILLE_ACQUISITION_DONNEES_FR.md` §2.
