<!-- Dérivé de docs/SUBMISSION_ARTIFACTS/COMMANDES_EN_LIGNE_FR.md @ 86088e4 -->
# Commandes en ligne (plateformes de livraison et webshop)

**Plateforme :** Android 13 (API 33), terminal Sunmi D3 Pro (variante avec services Google)
**Date :** À effectuer (EV-18 : date de dépôt)
**Code :** `crates/pos-engine/src/commands/webshop.rs`, `crates/pos-engine/src/commands/integrations.rs`, `crates/pos-engine/src/commands/menu_sync.rs`, `crates/pos-engine/src/commands/menu_remote.rs`, `crates/pos-hubrise/src/webshop.rs`, `crates/pos-pili-api/`
**Références SPF :** FAQ producteurs Q203, Q204 a/b, Q206, Q209, Q211, Q212, Q213, Q301

---

## 1. Périmètre

Les commandes passées hors de la caisse (plateformes de livraison telles
que Deliveroo ou Uber Eats, webshop propre de l'établissement) arrivent
dans pili-pos-android par pili-api, le serveur de l'éditeur. La caisse
ne parle jamais aux plateformes ni à HubRise (service tiers de
concentration de commandes) : pili-api le fait. La caisse tire les
commandes de pili-api, renvoie leurs statuts et synchronise sa carte
avec le tableau de bord pili-api dans les deux sens (§8). Le contrat est
`docs/internal/design/EXTERNAL_ORDERS_API.md` (v1.1, section 5 pour la carte). Le code est celui du
moteur fiscal ; l'application Android ajoute le panneau de réglage
(§11) et l'écran des commandes (§12). Chaque commande en ligne se termine par un événement N
signé par le FDM (FAQ Q203 a), créé sur ce terminal, au nom de
l'employé qui l'accepte.

L'intégration fait partie du binaire certifié (feature Cargo `cert`,
qui inclut `hubrise`). Il n'existe qu'un seul binaire : son
fonctionnement se règle par installation (§2), jamais par une autre
build.

## 2. Activation par installation

| Élément | Comportement |
|---|---|
| Valeur de départ | Clé `online_orders_enabled` (ancien nom `hubrise_enabled`) du `pos.json` du lot de configuration signé, `false` par défaut. |
| Changement | Un Gérant (rôle `admin`), connecté avec son PIN, dans Réglages > Intégrations. Un Serveur ou un Apprenti ne peut pas. |
| Priorité | Le dernier changement l'emporte. Une nouvelle valeur de `pos.json`, lue au démarrage du moteur (donc après l'import d'un nouveau lot), compte comme un changement. |
| Journal | Chaque changement est inscrit dans `integration_switch_log` (date, valeur, source `config` ou `admin`, INSZ du Gérant). Table en ajout seul : des déclencheurs SQLite refusent toute modification ou suppression. Le journal est affiché dans Réglages. |
| Liaison pili-api | Section `pili_api` de `pos.json` : adresse du serveur (`url`, HTTPS) et fichier du jeton de l'installation (`token_file`), qui voyage dans le lot signé (`MANUEL_INSTALLATION_FR.md` §4.2). Le jeton n'est jamais dans la base, un journal ou `pos.json`. Sans cette section, aucune commande n'arrive. Une adresse en `http://` vers une autre machine que la machine elle-même (127.0.0.1, localhost, [::1], 10.0.2.2) est refusée : aucune requête n'est envoyée et l'état de la liaison affiche le problème. Une redirection de pili-api n'est jamais suivie : le jeton ne part qu'à l'adresse configurée. |
| Coupure refusée | Tant qu'une commande en ligne n'est pas soldée (en attente, en signature, enregistrée P, remboursement ou clôture à faire), la coupure est refusée avec le nombre de commandes concernées. |

Intégration coupée :

- aucune réception de commande, aucun envoi de statut ni de produit épuisé ;
- la synchronisation de la carte (§8) continue : elle ne dépend que de la section `pili_api` ;
- aucune nouvelle commande en ligne acceptée, refusée ou relue ;
- les ventes de la caisse ne sont jamais transmises, intégration activée ou non ;
- l'écran des commandes en ligne et les réglages des commandes en ligne sont masqués
  dès qu'il ne reste aucune commande en ligne à solder.

Une commande déjà signée reste toujours soldable, intégration coupée :
encaissement d'une commande enregistrée (P puis N), remboursement
d'une commande annulée, clôture à 0,00 EUR. Aucune vente signée ne
peut donc rester sans suite.

Code : `crates/pos-engine/src/commands/integrations.rs` (`require_hubrise`,
`do_set_hubrise_enabled`), `crates/pos-db/src/queries/integrations.rs`,
`crates/pos-hubrise/src/switch.rs`.

## 3. Réception et contrôle

1. La caisse tire la commande de pili-api (toutes les 10 secondes, ou
   sur « Actualiser les commandes ») ; elle l'enregistre comme commande
   en attente (table `webshop_orders`, état `pending`) et répond
   `received`. Rien n'est signé à ce stade. « Actualiser les commandes »
   lance aussi un passage de synchronisation de la carte (§8), mais
   n'attend pas plus de 3 secondes avant de tirer les commandes ; le
   passage continue seul et, s'il écrit la carte, rapproche à nouveau
   les commandes « à vérifier ».
2. Chaque article, option et frais est rapproché du menu de la caisse
   (le menu est celui de la caisse, §8). Le
   taux de TVA vient toujours du menu de la caisse (sur place, ou à
   emporter pour la livraison et l'enlèvement) : une commande de
   pili-api ne porte pas de taux de TVA. La somme des lignes doit
   égaler le total de la commande.
3. Le mode de paiement est classé :
   - **payée** : les paiements couvrent le total et aucun n'est en
     espèces ;
   - **à payer** : aucun paiement, ou paiement en espèces à la
     livraison ou à l'enlèvement.
4. Tout écart (article inconnu, total incohérent, paiement ambigu,
   canal inconnu) place la commande « à vérifier » :
   elle ne peut pas être acceptée, seulement refusée. Elle est
   rapprochée à nouveau après chaque modification de la carte et à
   chaque « Actualiser les commandes ».

Les commandes en ligne n'apparaissent jamais dans les tables ni dans
les ventes à emporter de la caisse, et la caisse ne peut ni les
encaisser comme une vente directe ni proposer les types de paiement
APP ou ONLINE.

## 3 bis. Données de clients

Intégration activée, le POS traite des données de clients (voir
`SECURITE_BD_FR.md` §6) :

- chaque commande reçue est convertie dans le modèle interne (format
  des commandes HubRise, `crates/pos-pili-api/src/convert.rs`) et
  conservée sous cette forme (`orders.raw_hubrise_json`), avec le nom,
  le téléphone et l'adresse du client ; aucune purge automatique. Seule
  une commande mise de côté (illisible, ou refusée telle quelle) garde
  ce qui a été reçu, tel quel
  (`pili_api_failed_orders.raw_json`) ;
- le ticket client non fiscal (`pos_print::customer_slip`) imprime le
  nom, le téléphone et l'adresse ; le ticket cuisine
  (`pos_print::kitchen_ticket`) imprime les lignes et les notes ;
- les ventes de la caisse ne sont jamais envoyées : seuls partent vers
  pili-api les statuts des commandes en ligne, les produits épuisés et
  les modifications de la carte (sans données de client ; chacune porte
  le nom de son auteur, le Gérant qui l'a faite, voir
  `PROFIL_ENTREPRISE_FR.md` §6) ;
- le jeton de l'installation est dans un fichier à part (section
  `pili_api` de `pos.json`), jamais dans `pos.db` : ni les sauvegardes ni
  l'export du Gérant pour le SPF ne le contiennent. Les anciennes données
  de connexion HubRise sont effacées par la migration 94. Sur Android, la
  base est dans le stockage privé de l'application : aucun autre programme
  ni compte du terminal ne la lit. L'export nocturne n'envoie que la
  sauvegarde chiffrée et une copie statistique sans donnée de client
  (`EXPORT_NOCTURNE_FR.md` §5 et §6.3).

## 4. Événements signés

| Situation | Moment | Événement | Paiement | Ticket |
|---|---|---|---|---|
| Commande payée (plateforme) | Acceptation | N | `APP` | Ticket de caisse TVA papier |
| Commande payée (webshop) | Acceptation | N | `ONLINE` | Ticket de caisse TVA papier |
| Commande à payer | Acceptation | P (`signOrder`) | aucun | Bon de cuisine (« ceci n'est pas un ticket de caisse TVA valable ») |
| Commande à payer | Remise et encaissement | N, qui clôt le P (FAQ Q203 b) | espèces, carte, chèques-repas, comme à la caisse | Ticket de caisse TVA papier |
| Commande annulée par le restaurant (webshop et Uber Eats) | Confirmation par le PIN d'un Gérant, commande acceptée et pas encore remise | N de remboursement avec `fdmRef` (payée), ou corrections et N à 0,00 EUR (à payer), comme au §6 | `APP` ou `ONLINE` | Comme au §6 |
| Commande refusée | Refus, avec un motif (« Rupture de stock », « Trop de commandes », « Restaurant fermé » ou « Autre ») envoyé à pili-api (`out_of_stock`, `too_busy`, `closed`, ou aucun) | aucun | aucun | aucun |

Chaque commande porte un `costCenter` :

- `type` : `PLATFORM` pour une plateforme, `WEBSHOP` pour le webshop
  propre ;
- `id` : le canal (par exemple `DELIVEROO`) ;
- `reference` : l'identifiant externe de la commande (donné par pili-api), unique et
  identique pour le P et le N d'une même commande (FAQ Q211, Q212). Une
  commande reçue par HubRise avant le passage à pili-api, que pili-api
  renvoie sous un nouvel identifiant, est reconnue par son identifiant
  HubRise et garde celui-ci comme référence de toutes ses signatures
  (`webshop_orders.fiscal_reference`, `SCHEMA_BD_FR.md` §5.1).

Le `userId` est l'INSZ de l'employé qui accepte (rôle Serveur ou
Gérant ; un Apprenti ne peut pas accepter) et le `deviceId` celui du
terminal : l'événement est créé sur ce terminal. L'identité système
`00000000029` n'ouvre que la fiche de la commande reçue, avant toute
acceptation ; elle n'est l'opérateur d'aucun événement signé.

Les lignes sont celles commandées par le client, consolidées (FAQ
Q213 b). Les modifications faites par le client sur la plateforme ne
sont pas des corrections de l'employé et ne sont pas enregistrées
comme telles (FAQ Q213 a) : une modification reçue après la signature
place la commande « à vérifier », sans rien signer.

L'acceptation est refusée en mode formation : une commande en ligne
est toujours une vente réelle.

## 5. Remises et frais

- **Remises** (code promo, réduction du webshop ou de la plateforme) :
  envoyées au FDM comme `priceChanges` de portée `EVENT`, type
  `PUBLIC`, réparties sur les lignes de produits au prorata de leur
  montant (méthode du plus grand reste, au cent près). Le ticket
  affiche la remise, et les totaux par taux de TVA sont nets.
  Enregistrées dans `order_price_changes` (ajout seul).
- **Frais de livraison ou de service** : un frais facturé par
  l'établissement est vendu comme une ligne, sa TVA répartie sur les
  taux des produits de la commande au prorata de leur montant net. Un
  frais perçu par la plateforme n'est pas le chiffre d'affaires de
  l'établissement : pili-api le marque `kept_by_restaurant: false` et la
  caisse l'écarte de la commande et de son total à la réception
  (`crates/pos-pili-api/src/convert.rs`). Les canaux connus incluent
  les autres frais (`hubrise_channels.charge_policy` = `include`,
  migration 94) ; un canal ajouté à la main par un Gérant commence en
  « Frais exclus » (`exclude`). Un Gérant peut changer ce réglage canal
  par canal.

## 6. Annulations et remboursements

| Annulation reçue | Traitement |
|---|---|
| Avant l'acceptation | La commande est annulée localement. Rien n'est signé. |
| Après le N (commande payée) | La commande passe « remboursement à faire ». Rien n'est signé automatiquement. Un Gérant confirme le remboursement avec son PIN : un N de remboursement (`negQuantityReason` `REFUND`) reprend chaque ligne au prix de la vente, frais et remises compris, avec la `fdmRef` de la vente d'origine (FAQ Q301 a). Paiement `APP` ou `ONLINE` : la plateforme ou le prestataire de paiement rembourse le client, le tiroir reste fermé. |
| Après le P (commande à payer) | La commande passe « clôture à faire ». Chaque ligne est corrigée (`CORRECTION`), puis un N à 0,00 EUR avec un tableau `financials` vide (FAQ Q206 b) clôt le P avec le même `costCenter`, et son ticket de caisse TVA est imprimé (FAQ Q206, Q209). |

**Annulation par le restaurant.** Un Gérant peut annuler lui-même une
commande acceptée et pas encore remise, avec son PIN et un motif, là où
la source le permet (`can_cancel`, donné par pili-api : le webshop et
Uber Eats). La caisse marque la commande et met l'annulation dans la
file d'envoi vers pili-api dans la même transaction, puis signe aussitôt
le remboursement (après le N) ou la clôture (après le P) du tableau
ci-dessus. Si le FDM ne signe pas, la commande reste annulée et son
remboursement ou sa clôture attend sur l'écran, comme pour une
annulation reçue. Pour Deliveroo et Takeaway.com, qui n'acceptent pas
d'annulation après l'acceptation, la caisse refuse
(`webshop_cancel_not_possible`) et affiche le numéro du support de la
plateforme. Code : `commands/webshop.rs` (`do_cancel_webshop_order`),
test `hubrise_cancellations.rs`.

Une annulation faite pendant que la caisse était éteinte est trouvée à
la réception suivante : pili-api renvoie toute commande changée depuis
le dernier curseur lu (`pili_api_sync.order_seq`).

## 7. Pannes

- **FDM injoignable ou refus du FDM** à l'acceptation : rien n'est
  signé, la commande revient en attente, pili-api n'est pas informé, et
  le même message d'erreur qu'à la caisse est affiché. L'acceptation
  peut être relancée.
- **Double appui ou événement reçu deux fois** : la commande est
  réservée (`pending` vers `signing`) avant l'appel au FDM ; une
  seconde acceptation est refusée.
- **Arrêt brutal pendant la signature** : au démarrage, une commande
  restée en `signing` est marquée signée si l'archive fiscale contient
  son événement, sinon elle revient en attente. Un remboursement ou une
  clôture interrompus sont terminés ou proposés à nouveau.
- **Erreur locale à la réception** (base de données) : la page de
  commandes reçue est annulée en entier et le curseur ne bouge pas ; la
  même page est relue au passage suivant. Seule une commande illisible,
  ou refusée telle quelle, est mise de côté (`pili_api_failed_orders`) ;
  leur nombre est affiché dans l'état des commandes en ligne.
- **Même commande HubRise sous un second identifiant pili-api** : une
  commande que la caisse détient déjà sous son identifiant HubRise (reçue
  avant le passage à pili-api, ou déjà reprise par pili-api) n'est jamais
  enregistrée une seconde fois : elle est mise de côté avec sa raison, et
  aucun second événement n'est signé. À la reprise d'une commande reçue
  par HubRise, les statuts pas encore envoyés passent sous l'identifiant
  pili-api, et le premier contenu reçu de pili-api n'est pas pris pour
  une modification après signature.
- **pili-api injoignable** : la caisse continue de vendre (elle marche
  entièrement hors ligne) ; après une signature, la vente reste signée,
  le statut à envoyer attend dans une file locale (`hubrise_outbox`) et
  part au retour de pili-api.

## 8. Menu de la caisse et synchronisation de la carte

La carte se modifie sur la caisse, même hors ligne (*EDITEUR_CARTE_FR.md*),
et, quand la section `pili_api` est configurée, dans le tableau de bord
pili-api. Les deux côtés se synchronisent, intégration activée ou non
(`crates/pos-pili-api/src/catalog_sync.rs`, `catalog_pull.rs`) :

| Étape | Comportement |
|---|---|
| Journal local | Sur toute installation, avec ou sans la section `pili_api` : chaque enregistrement de l'éditeur et chaque changement d'allergènes inscrit un changement par champ modifié dans `catalog_changes` (ajout seul), dans la transaction de la modification. Un élément neuf est un seul changement `_create`. Rien n'est envoyé sans la section `pili_api`. |
| Première synchronisation | La caisse lit `GET /catalog`. pili-api n'a pas de carte : la caisse envoie la sienne (`PUT /catalog`, avec un `export_id`), et chaque article garde son identifiant externe ou reçoit une clé stable (`pos-i<id>`). pili-api en a une : la caisse la fusionne d'abord, champ par champ, avant d'envoyer quoi que ce soit. Une réponse perdue est reconnue par son `export_id` ou l'empreinte SHA-256 de la carte envoyée (migrations 98 et 99). |
| Envoi | Toutes les 30 secondes, et dès un enregistrement : les changements en attente, du plus ancien au plus récent (`POST /catalog/changes`). Hors ligne ou serveur en panne, ils attendent (nouvelle tentative de 30 s, doublée jusqu'à 30 min). |
| Réception | Au même passage : `GET /catalog/changes`. Chaque changement du tableau de bord est jugé, inscrit dans `catalog_changes` (`origin = 'dashboard'`) puis, s'il gagne, appliqué. |
| Règle de conflit | Par champ, la dernière modification l'emporte (`catalog_field_clock`) ; à égalité, le tableau de bord. La perdante est inscrite `superseded` et n'est pas appliquée. |
| Écriture locale | Avec les contrôles de l'éditeur (nom dans la langue fiscale, prix de 0 à 999 999 centimes, code de TVA parmi A, B, C, D, X, code de produit unique, jamais prix libre et vente au poids ensemble, groupe et option jamais déplacés) et ses requêtes, une ligne de `menu_change_log` par écriture avec l'auteur `pili-api:<auteur>` (allergènes : `allergen_change_log`). Un changement refusé est inscrit `invalid` avec son motif, sans bloquer les suivants ; un élément dont le parent manque attend. Champs modifiables : *EDITEUR_CARTE_FR.md* §4 bis (dont prix, codes de TVA, noms, présence à la caisse, envoi en cuisine, prix libre, vente au poids). |
| Autorisation | Un changement reçu ne passe par aucun contrôle de droits de la caisse : il est autorisé par le compte du restaurant sur le tableau de bord pili-api, pas par un rôle de la caisse. Son auteur est un texte libre donné par pili-api. |
| Après l'écriture | Un passage qui a écrit au moins un changement reprend les commandes en ligne encore « à vérifier » (`webshop_orders`, jamais une commande signée) contre la nouvelle carte, comme après un enregistrement à la caisse (§3). |
| Lignes système | Le produit « Bon cadeau » et sa catégorie (`pili:`) ne sont jamais envoyés ; tout changement reçu à leur sujet est refusé. L'état « épuisé » reste sur `PUT /inventory` (intégration activée seulement). |

Garantie fiscale : un changement reçu du tableau de bord a, sur les
données de la caisse, les mêmes effets que la même modification faite
par un Gérant dans l'éditeur (il n'est pas autorisé de la même façon,
voir ci-dessus). Il est journalisé en ajout seul et ne touche aucune ligne de
commande, aucun événement signé, aucun ticket : une ligne de commande
garde l'instantané de son nom, de son prix, de son étiquette de TVA et de
son département (AM du 29 avril 2024, art. 44 ; *EDITEUR_CARTE_FR.md* §4).
Le prix, les codes de TVA, le prix libre et la vente au poids d'un
produit peuvent donc changer depuis le tableau de bord ; seules les
lignes ajoutées ensuite les utilisent. Une vente au poids est signée
`KILOGRAM` ; une ligne déjà dans une commande ouverte reste signée à la
pièce (*EDITEUR_CARTE_FR.md* §4 bis).

Le bouton « Exporter le catalogue » (`export_catalog`) reste ; il lance
le même passage que « Synchroniser le menu », première synchronisation
comprise (`GET /catalog` d'abord : toute la carte n'est envoyée que si
pili-api n'en a pas, sinon la sienne est fusionnée). Un `PUT /catalog`
n'atteint donc jamais un pili-api qui détient déjà une carte. Le panneau « Synchronisation du menu » (Gérant) montre
l'état et lance un passage (`sync_catalog_now`,
`MANUEL_UTILISATEUR_FR.md` §12.7 bis). Une commande en ligne se rapproche
de la carte de la caisse (§3).

Les taux de TVA : 21 % donne A, 12 % donne B, 6 % donne C, 0 % donne
D. Le taux sur place fixe la TVA d'une consommation sur place, le taux
à emporter celle de la livraison et de l'enlèvement.

## 9. Schéma

Migrations 20 à 25, 94 et 95 à 100 (`crates/pos-db/src/schema_hubrise.rs`,
`crates/pos-db/src/schema_catalog.rs`, `crates/pos-db/src/schema_menu_sync.rs`), détaillées dans
`SCHEMA_BD_FR.md` §5 :

| Version | Contenu |
|---|---|
| 20 | File d'envoi des statuts (ordre par commande, nouvelles tentatives) ; l'ancien état de connexion HubRise, vidé par la migration 94 |
| 21 | Identifiants externes des articles (gardés pour l'export de la carte) ; l'état de synchronisation n'est plus utilisé depuis la migration 94 |
| 22 | `webshop_orders`, `hubrise_channels`, `hubrise_cash_payment_refs` |
| 23 | `order_price_changes` (ajout seul) |
| 24 | Frais des plateformes exclus par défaut (remis à inclus par la migration 94) |
| 25 | `integration_switches`, `integration_switch_log` (ajout seul) |
| 94 | Liaison pili-api : `pili_api_sync` (curseur, état de la liaison, dernier export de la carte), `pili_api_failed_orders` (commandes illisibles ou refusées, mises de côté ; une erreur locale fait relire la page) ; vide l'ancienne connexion HubRise, met de côté ce qui lui était destiné et libère le menu |
| 95 | Synchronisation de la carte : `catalog_changes` (journal, ajout seul), `catalog_change_state`, `catalog_field_clock`, `catalog_known_keys`, `catalog_sync_cursor` |
| 96 | Réception des changements du tableau de bord : état de la réception dans `catalog_sync_cursor` |
| 97 | Nature de la dernière erreur de synchronisation |
| 98 | `export_id` et empreinte SHA-256 de la carte envoyée à la première synchronisation |
| 99 | `catalog_sent_exports` (cartes envoyées avant la fin de la première synchronisation), compteur des remises à zéro du flux ; colonne `retry_at`, plus utilisée depuis l'étape 6b |
| 100 | Étape 6b de pili-api : `catalog_pending_keys` (clés en attente d'une liaison manuelle dans le tableau de bord), changements mis de côté pour elles (`catalog_change_state.held_reason`, `held_entity`, `held_key`), date de lecture de la liste et fusion après une remise à zéro du flux (`catalog_sync_cursor.pending_keys_at`, `restoring`), `catalog_publish_requests` (demandes de publication de la carte, jamais supprimées, mises à jour à chaque nouvel état) |

## 10. Preuves

Tests d'intégration, exécutés contre un FDM simulé et un pili-api
simulé dans le processus (`cargo test -p pos-engine --no-default-features --features cert`) :

| Fichier | Couvre |
|---|---|
| `crates/pos-engine/tests/hubrise_orders_ingest.rs` | Réception, contrôle, « à vérifier », exclusion des tables et ventes à emporter |
| `crates/pos-engine/tests/hubrise_orders_signing.rs` | N à l'acceptation (APP, ONLINE), TVA B sur place et C en livraison, P puis N à la remise avec le même `costCenter`, refus jamais signé, double appui, FDM injoignable, arrêt brutal, mode formation et Apprenti refusés |
| `crates/pos-engine/tests/hubrise_cancellations.rs` | Annulation avant acceptation, remboursement par un Gérant avec `fdmRef`, clôture d'un P par corrections et N à 0,00 EUR, annulation faite caisse éteinte trouvée à la réception suivante |
| `crates/pos-engine/tests/hubrise_discounts.rs` | Remises en `priceChanges` sur le N, le P et le remboursement |
| `crates/pos-engine/tests/hubrise_switch.rs` | Intégration coupée : aucun appel, aucune acceptation ; une commande signée reste soldable ; changements par un Gérant seulement, journalisés ; coupure refusée tant qu'une commande n'est pas soldée |
| `crates/pos-engine/tests/pili_api_catalog_export.rs` | Export manuel de la carte, un passage de synchronisation : réservé au Gérant, commandes en ligne activées ou non, carte entière envoyée quand pili-api n'en a pas, clés stables, codes d'erreur de la synchronisation, points refusés affichés et bornés |
| `crates/pos-engine/tests/pili_api_catalog_sync.rs` | Journal et envoi des modifications de la caisse : première synchronisation (l'export manuel sur une carte existante la fusionne sans `PUT`), hors ligne, ordre, nouvel envoi après une panne, intégration coupée, « Bon cadeau » jamais envoyé, commande ouverte et événement signé inchangés |
| `crates/pos-engine/tests/pili_api_catalog_pull.rs` | Application des modifications du tableau de bord : contrôles de l'éditeur, lettre de TVA refusée, dernière modification gagnante, journal `pili-api:<auteur>`, lignes système refusées, commande ouverte et événement signé inchangés, ligne ouverte restée à la pièce après un passage à la vente au poids ou au prix libre |
| `crates/pos-engine/tests/pili_api_menu_sync.rs` | Panneau et bouton : réservés au Gérant, codes d'erreur, hors ligne, intégration coupée |
| `crates/pos-engine/tests/pili_api_adoption.rs` | Commande à payer dont le P a été signé sous son identifiant HubRise, reprise par pili-api sous un autre identifiant : le N de la remise porte le même `costCenter` que le P ; le statut part sous l'identifiant pili-api |
| `crates/pos-engine/tests/pili_api_transport.rs` | Réception et statuts par pili-api : jeton refusé, serveur injoignable, refus définitifs mis de côté |

Aucun appel réel n'est fait depuis l'application Android pour ce
dossier. Les tests
de l'écran sont dans `android/app/src/test/kotlin/dev/nuagemagique/pilipos/feature/`
(`settings`, `webshop`). Captures des deux écrans sur le D3 Pro émulé : A52, A112 et A114 de *CAPTURES_ECRAN_FR.pdf* ; la capture de la confirmation du refus est à reprendre.

## 11. Panneau des commandes en ligne sur Android

Écran Réglages (`docs/android/parity/settings.md`), panneau « Intégrations »
puis section « Commandes en ligne ». Il n'y a aucune connexion à faire sur le
terminal : la liaison est réglée par l'installateur (§2). Le panneau montre
l'état de la liaison (non configurée, OK, problème), la dernière réception,
les problèmes (jeton refusé, réception en échec, envois mis de côté,
commandes illisibles) et le bouton « Actualiser les commandes ». Un Gérant y
voit en plus l'export de la carte (§8) et les canaux (§5). Sur la caisse portable, l'export
lance la synchronisation de la carte (§8) ; le panneau « Synchronisation du menu » est
À effectuer (`docs/android/phases/CATALOG_SYNC_KOTLIN.md`).

## 12. Écran des commandes en ligne sur Android

Le bouton « En ligne » du bandeau, avec le nombre de commandes en attente,
ouvre l'écran (`docs/android/parity/webshop.md`). Il liste les commandes du
moteur (`hubrise_list_webshop_orders`) et suit ses événements ; il ne calcule
aucun montant. Colonnes « Nouvelles », « En cuisine », « Prêtes » (et « Terminées »
sur demande). Chaque carte montre le logo du canal (Deliveroo, Uber Eats,
Takeaway.com, ou celui de Pili pour le webshop du restaurant ; un autre canal est
écrit en texte), le service, l'âge et les
actions du moteur : « Accepter » (§4), « Commencer », « Prête », « En livraison »,
« Terminer », « Refuser », « Annuler », « Retarder », « Ticket cuisine »,
« Ticket client ». Le moteur dit ce qui est possible pour chaque source
(`commands/online_times.rs`) : les heures proposées au-dessus d'« Accepter » (« Prête à quelle heure ? »), les
minutes de « Retarder » (+15, +30, +45 sur le webshop ; +4, +6, +10 sur
Deliveroo, 10 minutes au plus en tout ; aucune ailleurs) et « Annuler » (§6).
« Refuser », « Annuler » et « Rembourser » (§6, Gérant seulement) demandent une
confirmation.

Une nouvelle commande s'affiche par-dessus tout écran avec le temps qui reste pour
répondre (Deliveroo 3 minutes, Takeaway.com 5, Uber Eats 10), « Accepter » et
« Refuser », et sonne toutes les 10 secondes jusqu'à la réponse ; pendant un
encaissement, seul un bandeau s'affiche. La carte montre aussi, à part de la
remarque du client : le numéro à appeler (celui du client pour le webshop, celui du
support avec son code pour une plateforme), les extras demandés, la monnaie à
préparer, un bord vert, orange ou rouge selon l'heure promise, et le ticket de
cuisine qui n'est pas sorti. Un bandeau dit quand la liaison avec pili-api est
coupée. L'application joue le carillon (`OrderChime`).
