<!-- Dérivé de docs/SUBMISSION_ARTIFACTS/FLUX_DONNEES_FR.md @ 86088e4 -->
# Description des flux de données - pili-pos-android SCE 2.0

**Plateforme :** Android 13 (API 33), terminal Sunmi D3 Pro (variante avec services Google)

Ce document parcourt une journée de service complète dans un
restaurant à travers le système pili-pos-android, en montrant quelles données circulent
et où à chaque étape. Il complète `DOCUMENT_PROCESSUS_TECHNIQUE_FR.md`
(qui décrit l'architecture statique) en suivant les données le long
d'un parcours utilisateur.

**Couche d'interface sur Android.** Les règles fiscales sont celles du
moteur (`crates/pos-engine`).
L'interface est en Kotlin et Compose ; elle appelle le moteur par
UniFFI (`libpos_ffi.so`, `docs/android/FFI.md`) : chaque commande
`commands::<module>::do_<fonction>` citée ci-dessous est la méthode
correspondante de `PosEngine` (`login`, `addOrderLine`, `checkout`,
`generateZReport`...), table de correspondance de `FFI.md` §11 ; les
événements du moteur (`fdm-status`, `presence-failed`...) arrivent par
`events()`. Aucune règle fiscale ni calcul de montant n'est en Kotlin.
Là où le texte dit « l'interface », lire cet écran Compose.

## 1. Début de service - Pointage entrée (Événement S)

**Action utilisateur.** L'opérateur allume le terminal. L'application
démarre seule, en plein écran verrouillé (Lock Task,
`PLATEFORME_ANDROID_FR.md` §3). L'écran de login demande un INSZ.
L'opérateur entre 11 chiffres sur le pavé numérique.

**Circulation des données.**

1. Écran de login (`LoginRoute`) → `commands::auth::do_login(insz, pin)` (`PosEngine.login`).
2. `pos-db::queries::users::get_user` → ligne SQLite `users` ; le PIN
   est comparé à son hash bcrypt.
3. L'état de session de l'application enregistre `(insz, name, role)`.
4. L'interface ouvre l'écran des tables (`TablesRoute`). Le pointage d'entrée est fait
   par le moteur, pas par l'UI : `do_login` (`commands/auth.rs`) met
   l'entrée en file et un processus de présence
   (`crates/pos-engine/src/background.rs`) appelle
   `commands::social::do_work_in()` - un événement fiscal **S** - sauf
   si l'employé a déjà un poste ouvert (cas d'un écran simplement
   verrouillé). La connexion n'attend pas le FDM ; si l'entrée n'est
   pas enregistrée, le moteur émet l'événement `presence-failed` que
   l'interface se contente d'afficher :
   - Clé de doublon FDM construite à partir de `pos_id`,
     `pos_date_time`, `terminal_id`, `"WORK_IN"`, et du prochain
     compteur séquentiel (lu sous le verrou de signature, voir
     *STRATEGIE_COMPTEURS_FR.md* §5).
   - Corps JSON canonique POST sur l'endpoint GraphQL du FDM.
   - Sur succès : le FDM renvoie short signature + compteurs ;
     ligne ajoutée à `fiscal_events` en une seule transaction ;
     une ligne `staff_shifts` ouverte (migration 9) dans la même
     transaction.
   - Le ticket n'est **pas** imprimé pour les événements S.

## 2. Ouverture d'une table - Commande (Événement P)

**Action utilisateur.** L'opérateur tape Table 12 ; la grille du menu
se charge. Les clients commandent trois plats ; l'opérateur appuie sur
"Envoyer en cuisine".

**Circulation des données.**

1. L'écran de commande (`OrderRoute`) appelle `commands::order::do_add_order_line` une
   fois par plat. Chaque appel écrit une ligne `order_lines` avec le
   nom dénormalisé, le label TVA, le prix unitaire (depuis
   `menu_items`), et les éventuels modificateurs.
2. "Envoyer en cuisine" déclenche `commands::tables::do_sign_table_order` :
   - Construit un `OrderInput` pour **P** (pro forma) - même forme
     qu'une vente mais sans paiement.
   - Sérialisé en JSON canonique, stocké dans `pending_signs` avant
     l'envoi (voir §3, étape 5).
   - Le FDM signe ; on archive l'événement P.
   - `pos-print::bar_ticket::format_bar_ticket` (via
     `commands/bar_slip.rs`) construit le ticket de commande des seules
     lignes qui viennent d'être signées, pour les produits marqués
     `kitchen_printer`, et l'envoie à l'imprimante cuisine si elle est
     configurée (destination TCP distincte de l'imprimante du ticket
     client principal), sinon à l'imprimante principale.

Le compteur fiscal **P** avance de 1. Le compteur **N** reste intact
jusqu'à ce que le client paie effectivement.

## 2 bis. Changement de table (Événement P)

**Action utilisateur.** Les clients changent de place : l'opérateur
touche « Changer de table », choisit la table libre et valide.

**Circulation des données.**

1. L'interface appelle `commands::table_transfer::do_transfer_table`
   (commande `transfer_table`). Sous le verrou de signature, la caisse
   refuse une même table, une table occupée, une table hors plan, une
   commande qui n'est pas en salle ou sans article.
2. Les articles pas encore envoyés sont enregistrés (événement P) sur
   l'ancienne table.
3. Le déplacement est construit (`transfer.from` en quantités négatives,
   `transfer.to` en quantités positives, même référence), stocké dans
   `pending_signs`, signé par le FDM et archivé (événement P). Dans la
   même transaction, la commande prend le numéro de la nouvelle table.
4. Un bon « TRANSFERT DE TABLE » sort à l'imprimante du bar.

Le compteur **N** reste intact. Une réponse du FDM arrivée en retard a
le même effet.

## 2 ter. Remise à la caisse (priceChanges)

1. Le Gérant choisit la remise (pourcentage, montant ou « Offert », sur
   la commande ou sur une ligne) et la confirme par son PIN.
2. La caisse calcule le net, répartit la remise au centime près et
   inscrit la pose dans `order_price_changes` et `till_discounts`.
3. Commande en cours : la remise part avec la vente (N, §3) en
   `priceChanges`. Commande déjà enregistrée en salle : un événement P est
   signé tout de suite ; sans réponse du FDM, il est repris
   (`pending_signs`).
4. « Retirer la remise » (même PIN) inscrit un retrait et rétablit le
   prix d'origine. Le motif ne quitte jamais la caisse.

## 2 quater. Note de cuisine (donnée locale)

1. Le personnel touche « Note » sur une ligne et tape la note (60
   caractères au plus).
2. `commands::order::do_set_line_note` vérifie la note et l'écrit dans
   `order_lines.kitchen_note` ; rien n'est journalisé, rien n'est signé.
3. Avant l'envoi de la ligne, la note part avec l'article sur le bon de
   commande (`commands/bar_slip.rs`), qui note ensuite la valeur imprimée
   dans `order_lines.kitchen_note_printed`.
4. Après l'envoi, une note différente de la note imprimée sort sur un
   bon « MODIFICATION » ; si l'impression échoue, la valeur imprimée ne
   change pas et valider de nouveau la même note réimprime le bon.
5. Aucun message au FDM, aucun ticket TVA, aucune addition, aucune
   copie et aucun export ne contient la note.

## 2 quinquies. Service en plusieurs temps (donnée locale de cuisine)

1. Un Gérant règle le temps de chaque catégorie (`commands::courses::do_set_course_settings`, journal des
   réglages). Une ligne nouvelle prend le temps de sa catégorie (`order_line_courses`).
2. À l'envoi (événement P, ou N d'une vente directe), le ticket de cuisine imprime les lignes du temps 0 et des
   temps libérés, groupées sous un en-tête ; les autres sont retenues. Le temps vit dans `CartLine` et
   `TableInfo`, **jamais** dans les lignes d'une demande signée, un nom de produit ou un département.
3. « Envoyer la suite » (`do_send_next_course`) signe d'abord les lignes non enregistrées par le chemin habituel de la
   commande de table (module fiscal absent : refus, rien n'est signé ni imprimé), libère le temps suivant
   (`order_course_releases`) et imprime ses lignes ; une ligne n'est inscrite comme imprimée
   (`kitchen_slip_entries`) que si le ticket est sorti.
4. Aucun message au FDM, aucun ticket de T.V.A. ni export ne contient un temps.

## 2 sexies. Vente au poids (pesée locale, puis événement habituel)

1. L'opérateur touche un produit vendu au poids. `commands::scale::do_scale_start_weighing` envoie le prix au kilo à la
   balance et attend une pesée stable ; l'écran affiche la fenêtre « Pesée ».
2. La balance renvoie le poids, le prix unitaire et le montant. Le moteur les contrôle, puis écrit `scale_weighings` et
   la ligne dans la même transaction. Refus ou annulation : rien n'est écrit, sauf les étapes du contrôle (`scale_check_log`).
3. Aucun message au FDM à cette étape. La ligne suit ensuite le chemin habituel (P, N ou T), signée en `KILOGRAM`.
   Voir *BALANCE_FR.md*.

## 3. Le client paie - Vente (Événement N)

**Action utilisateur.** Le client demande l'addition. L'opérateur tape
"Payer" sur la table 12. Choisit "Carte". Le terminal carte renvoie
OK. L'opérateur confirme.

**Circulation des données.**

0. **Choix du support du ticket** (si `pos.json::digital_ticket` est
   configuré) : l'opérateur sélectionne Papier / E-mail / Les deux
   avant de taper "Payer" ; pour E-mail, une adresse est saisie et
   validée à l'écran (`delivery::resolve`). Un choix refusé (adresse
   invalide, terminal non configuré) s'arrête ici, avant tout appel
   FDM.
1. Écran d'encaissement (`CheckoutRoute`) → `commands::checkout::do_checkout_split` (`PosEngine.checkout`) avec
   `{order_id, payment_method: "card", amount_cents, delivery}`.
2. **Pas de pré-contrôle du statut FDM.** La vente passe par
   `checkout::sell` puis `signing::sign`. Si le FDM n'est pas joignable,
   `FdmError::outcome()` donne `NotSent` : la ligne `pending_signs`
   passe à `not_sent`, la commande renvoie « FDM not connected - cannot
   complete transaction », aucun compteur n'est consommé, aucune ligne
   métier n'est écrite. En parallèle, le moteur sonde le statut du
   FDM (`crates/pos-engine/src/commands/fdm_monitor.rs`, §8) ; l'interface
   n'affiche que l'indicateur et le voile bloquant qu'il lui communique.
3. Construit `SaleInput` à partir des lignes de commande, avec le
   support résolu à l'étape 0 dans `common.ticketMedium`. Le N ne porte
   pas de `fdmRef` vers l'événement P : le lien entre les P et le N de
   la table 12 est la référence du centre de coût, `O{id}` de la
   commande (`pos-fiscal::event::order_reference`), identique pour
   tous les événements de la commande (sur place ; une vente à
   emporter n'a pas de centre de coût).
4. Sous le **verrou de signature** unique (une seule opération signe à
   la fois), lecture du prochain numéro N (`peek_next`), sérialisation
   JSON canonique, stockage de la requête exacte dans `pending_signs`
   (statut `open`), puis appel `FdmClient::sign_sale`. Si une requête
   précédente est restée sans réponse, elle est d'abord renvoyée à
   l'identique (§8).
5. Sur succès FDM, dans une seule transaction SQLite :
   - Avance du compteur N (`fiscal_counters`).
   - Ajout de l'événement fiscal à `fiscal_events`.
   - Marquage de la ligne `orders` `status='closed'`.
   - Écriture de la ligne `payments`.
   - Ligne `pending_signs` passée à `signed` (avec `fiscal_event_id`).
   - Si un support numérique a été demandé : ajout d'une ligne
     `ticket_deliveries` (`delivery::enqueue_in_tx`) - texte du
     ticket + URL de vérification déjà figés, adresse masquée
     conservée en clair pour l'envoi à venir.
6. `pos-print::receipt::format_receipt` construit le ticket client :
   - En-tête (nom du restaurant, adresse, TVA).
   - Détail ligne par ligne.
   - Récapitulatif TVA (A=21%, B=12%, C=6%).
   - Bloc de données de contrôle issu de la réponse FDM.
   - QR Code Model 2, ECC M (version 3, 29×29 modules) à partir de
     l'URL 38 caractères fournie par le FDM.
7. Trame ESC/POS envoyée par TCP au TM-m30III - sauf pour un ticket
   "E-mail seul" dont l'envoi réussit dans le budget de 8 secondes
   (`delivery::deliver`), auquel cas aucun papier ne sort. Le
   tiroir-caisse n'est PAS ouvert (paiement carte).
8. Si un e-mail a été demandé : `delivery::deliver` tente l'envoi tout
   de suite via `pos_mail::outbox::send_now` (budget 8 s). Sur succès,
   la ligne `ticket_deliveries` passe à `sent` et l'adresse en clair
   est aussitôt effacée. Sinon, elle reste `pending` et le papier de
   secours part (§10 ci-dessous, remise en file en tâche de fond).

## 3 ter. Correction du moyen de paiement (Événement F)

**Action utilisateur.** Une vente a été encaissée avec le mauvais moyen :
le Gérant ouvre Rapports > Tickets, touche « Corriger le paiement » sur
la vente, choisit la ligne de paiement et le vrai moyen, puis saisit son
PIN.

**Circulation des données.**

1. L'interface lit les lignes de paiement (`commands::payment_correction::do_list_sale_payments`,
   commande `list_sale_payments`) : la caisse dit si la vente est
   corrigeable et pourquoi sinon.
2. La commande `correct_payment` vérifie le PIN du Gérant, puis, sous le
   verrou de signature, les règles (vente de la journée en cours, ni
   remboursée ni en ligne, pas déjà corrigée, ligne saisie à la main,
   pas d'arrondi).
3. La requête (ligne retirée en négatif, même montant sous le nouveau
   moyen, `fdmRef` de la vente) est stockée dans `pending_signs`, signée
   par le FDM et archivée (événement F). Une réponse arrivée en retard a
   le même effet.
4. Ni ticket ni ouverture du tiroir. Les rapports X et Z suivants
   comptent la correction dans les moyens de paiement.

## 3 quater. Bons cadeaux : vente d'un bon et paiement avec un bon (Événement N)

**Vente d'un bon.** 1. Le Serveur ou le Gérant touche « Bon cadeau » et tape le montant ;
`commands::gift_vouchers::do_add_gift_voucher_line` ajoute au panier la ligne du produit système « Bon cadeau »
(quantité fixe, code de T.V.A. X, département `GV`). 2. À l'encaissement (en espèces ou par carte seulement),
l'étape de préparation tire le code du bon (12 chiffres dont 2 de contrôle) et le garde avec la vente en attente
(`pending_signs`) : une réponse tardive du module fiscal crée le même code. 3. La demande N signée contient la
ligne X et les lignes de paiement habituelles ; **aucun code de bon n'y figure**. 4. Après la réponse du module
fiscal, la transaction SQLite de l'archive écrit l'événement N, le bon (`gift_vouchers`) et son mouvement
d'émission (`gift_voucher_movements`), puis le bon s'imprime (`gift_voucher_prints`, seulement si le ticket est
sorti).

**Paiement avec un bon.** 1. Le code est saisi sur le pavé ; `do_lookup_gift_voucher` montre le solde, la validité
et l'état (5 échecs par minute au plus ; code masqué partout sauf sur le bon imprimé). 2. La part retenue est la
plus petite du solde et du reste à payer ; la demande N porte une ligne de paiement `VOUCHER_STORE` (identité
« 8 », nom « Gift voucher », saisie `MANUAL`, montant exact, jamais arrondi). 3. Sous le verrou de signature et avant
l'envoi au module fiscal, le moteur contrôle que le bon existe, est du bon mode (formation ou réel), n'est ni
annulé ni expiré et que son solde couvre la part (`gift_voucher_not_found`, `_not_usable`, `_expired`,
`_insufficient`, `_payment_invalid`). 4. Dans la transaction d'archive qui suit la réponse du module fiscal, le
mouvement `redeem` débite le bon ; la table `payments` reçoit la ligne avec la méthode `other`. 5. Si le bon laisse un
solde, un petit ticket « solde du bon » s'imprime après le ticket de T.V.A. Rien ne quitte la caisse : une vente qui
vend un bon n'est envoyée à aucun serveur (les ventes de la caisse ne partent jamais vers pili-api).

**Remboursement.** Rembourser la ligne d'un bon non utilisé l'annule (mouvement `cancel`, même transaction que le N
négatif) ; un bon utilisé ne se rembourse pas. Une vente payée avec un bon se rembourse en espèces (choix de
l'établissement) ; le bon n'est pas recrédité. Voir *BONS_CADEAUX_FR.md*.

## 4. Rapport X en cours de service

**Action utilisateur.** Le gérant tape "Rapport X" dans la vue
rapports pour voir les totaux en cours.

**Circulation des données.**

1. Écran des rapports (`ReportsRoute`) → `commands::report::do_generate_x_report`.
2. Les événements de la période de réservation ouverte sont relus
   dans `fiscal_events` et agrégés par
   `pos-fiscal::report_totals::turnover`.
3. Construit `ReportTurnoverXInput` (pas de champ booking-date dans
   les rapports X selon v1.3).
4. Le FDM signe un événement **R** d'opération `ReportTurnoverX` (label `R`). Archivé
   dans `fiscal_events`.
5. Ticket imprimé pour le gérant. Les compteurs **ne** sont **pas**
   remis à zéro.

## 5. Fin de journée - Rapport Z (Événement R, double enveloppe)

**Action utilisateur.** Le gérant tape "Clôture journée".

**Circulation des données.**

1. Écran des rapports → `commands::report::do_generate_z_report`.
2. La commande émet **deux** événements R de manière atomique :
   - `ReportTurnoverZ` (`ReportTurnoverZInput`, inclut
     `report_booking_date`).
   - `ReportUserZ` (`ReportUserZInput`).
3. Sous le verrou de signature (une vente en cours est attendue puis
   comptée dans le Z) :
   - Lecture de deux numéros R consécutifs.
   - Les deux inputs forment **une seule requête** (M184,
     `ticket_count = 2` dans `pending_signs`), stockée avant l'envoi.
   - Sur succès, dans une seule transaction SQLite : avance des deux
     compteurs, ajout des deux lignes `fiscal_events`, insertion d'une
     ligne `z_reports` référençant l'événement turnover, fermeture de
     la période d'ouverture.
   - Si la requête n'est pas signée (non envoyée ou refusée), rien n'est
     archivé et les numéros restent libres. Si la réponse est perdue,
     la requête reste ouverte et est renvoyée à l'identique : le Z est
     archivé une seule fois, avec ses effets.
   - Le Z automatique (`close_overdue_day`, tick de 60 s) saute son
     tour si la signature est occupée et revérifie sous le verrou que
     la journée est toujours en retard : pas de second Z vide.
4. Une fois le Z archivé, sauvegarde de la DB SQLite vers
   `pos-YYYYMMDD-HHMMSS.db` dans `files/engine/backups/` (heure UTC,
   répertoire privé de l'application) via l'API Online Backup (`signing::follow_up` →
   `backup_database_impl`), avant l'impression. Le moteur garde les 7
   copies les plus récentes et supprime les plus anciennes (le journal
   fiscal de `pos.db` n'est jamais supprimé ; commit de cette règle dans
   le tag de gel : `4ff25b110c975d497f548538a08d81387b504b25` (commit « feat(engine): keep only the 7 newest database backups » du 2026-10-10, contenu dans l'étiquette de gel android-v1.0.0-rc3)).
5. Deux tickets de rapport Z sont imprimés.
6. Si la section `export` du `pos.json` du lot signé est renseignée, la fin de
   l'archivage et de l'impression réveille la tâche d'export (§9 ter) ;
   le Z n'attend ni son résultat ni sa fin. Un Z de formation ne la
   réveille pas.

## 6. Fin de service - Pointage sortie (Événement S)

**Action utilisateur.** L'opérateur touche sa tuile sur l'écran de connexion, puis "Fin de service".

**Circulation des données.**

1. Interface → `commands::social::do_end_shift`, qui contrôle le PIN puis appelle
   `do_work_out`.
2. Événement **S** construit (flag `work_out=true`). Verrou de
   signature, JSON canonique, FDM, archivage. Le poste ouvert de
   `staff_shifts` est clos dans la même transaction.
3. Le moteur ferme la session dans tous les cas ; l'interface revient à l'écran
   de login.

## 6 bis. Pointage d'un autre employé par le Gérant (Événement S)

**Action utilisateur.** Le Gérant ouvre "Config", panneau "Employés", et
touche "Arrivée" ou "Départ" sur la ligne d'un employé qui n'utilise pas
la caisse (profil « Présence seule », cuisine, plonge) ou qui n'a pas pu
se pointer lui-même.

**Circulation des données.**

1. UI → `commands::social::do_clock_in_employee` ou
   `do_clock_out_employee` (Gérant uniquement). Le moteur refuse, sans
   rien signer, dans cet ordre : appelant non Gérant, mode formation,
   utilisateur système, employé inconnu ou désactivé, le Gérant
   lui-même, arrivée alors que l'employé est en service, départ alors
   qu'il ne l'est pas.
2. Événement **S** construit au nom de l'**employé** (`employeeId` et
   `fiscal_events.user_insz` : son INSZ) par `commands::social::sign_work_event`,
   comme pour la connexion et la fin de service. Verrou de signature,
   JSON canonique, FDM, archivage.
3. Dans la même transaction, le poste de `staff_shifts` est ouvert ou
   clos et le Gérant est inscrit dans `started_by` ou `ended_by`.
4. Si le FDM est injoignable ou refuse, la commande répond « échec » avec
   le texte du FDM : rien n'est archivé, `staff_shifts` ne change pas.
5. L'UI relit les employés et les postes ouverts.

## 6 ter. Pointage par badge (Événement S)

**Action utilisateur.** L'employé présente son badge sur le lecteur,
depuis n'importe quel écran (option « Lecteur de badges », désactivée par
défaut). Un Serveur ou un Apprenti peut aussi s'en servir pour se
connecter (§1), et un employé peut terminer son service par badge depuis
l'écran de connexion (§6).

**Circulation des données.**

1. Lecteur → interface. Le lecteur USB (qui se comporte comme un clavier) ou, sur un appareil qui déclare du NFC et si le réglage l'a choisi, le lecteur NFC intégré (`NfcAdapter` en mode lecteur) remet un numéro brut à l'interface. Pour
   l'USB, l'interface reconnaît une rafale de touches physiques rapides
   terminée par Entrée (écart et longueur réglables) et la retient : le
   numéro n'arrive jamais dans un champ de texte. Réglage « Désactivé » :
   rien n'est lu.
2. Interface → `commands::badges::do_badge_tap` (numéro brut, indicateur
   « fin de service »), sans session requise : le badge est
   l'identification. Le moteur normalise le numéro (4 à 64 caractères
   hexadécimaux, sinon `badge_token_invalid`), le transforme en empreinte
   HMAC-SHA256 avec la clé de l'appareil (`badge.key`, hors de `pos.db`) ;
   **le numéro n'est plus jamais utilisé ni écrit** après ce point.
3. Anti-rebond : un second passage de la même empreinte pendant le
   traitement du premier, ou dans les 10 secondes qui suivent sa fin, est
   ignoré (aucun journal, aucun événement).
4. Recherche de l'empreinte dans `staff_badges` : inconnue
   (`badge_unknown`) ou retirée (`badge_revoked`), refus consigné dans
   `badge_scans`.
5. Décision (même ordre que dans `REPONSES_MANUEL_CERT_FR.md` §III.E) :
   session ouverte : bascule de présence de l'employé du badge, sans
   toucher à la session de l'opérateur (son propre badge est refusé,
   `presence_self`) ; écran de connexion en fin de service : départ seul
   (`presence_not_in` s'il n'est pas en service) ; écran de connexion avec
   la connexion par badge : session ouverte comme une connexion par PIN
   pour un Serveur ou un Apprenti (`logged_in`), PIN demandé pour un
   Gérant (`pin_required`, aucune session) ; sinon bascule de présence.
6. Bascule de présence : refusée en mode formation (`presence_training`) ;
   sinon `commands::social::sign_work_event` construit l'événement **S**
   au nom de l'**employé du badge** (`signWorkIn` s'il n'est pas en
   service, `signWorkOut` s'il l'est), exactement celui des flux §1, §6 et
   §6 bis : verrou de signature, JSON canonique, FDM, archivage dans
   `fiscal_events` (`user_insz` : l'INSZ de l'employé), ouverture ou clôture
   du poste de `staff_shifts` dans la même transaction (`started_by` et
   `ended_by` vides).
7. Le passage est consigné dans `badge_scans` (résultat, INSZ, référence de
   12 caractères de l'empreinte, jamais le numéro).
8. Si le FDM est injoignable ou refuse : résultat « échec de présence »
   avec le texte du FDM, rien n'est archivé, `staff_shifts` ne change pas,
   et rien n'est mis en tampon. L'interface affiche le texte du FDM.
9. Interface : message (« Arrivée · nom · heure » ou « Départ · nom ·
   heure », rouge pour un refus) et son ; l'activité de l'opérateur n'est
   pas renouvelée.

## 7. Facture B2B (Événement I) et envoi Peppol

Annexe *FACTURATION_PEPPOL_FR.md*. La facture est établie à partir de
ventes déjà encaissées ; elle ne modifie ni ces ventes ni leurs tickets.

**Action utilisateur.** Dans Rapports, onglet Tickets, le caissier ou le
gérant coche une ou plusieurs ventes, touche « Facture », choisit ou
saisit le client (numéro de TVA), contrôle l'aperçu puis touche
« Établir et imprimer la facture ».

**Circulation des données.**

1. `commands::invoice::do_invoice_preview` lit les ventes (événements N
   archivés), leurs lignes, la TVA et le total dans l'archive signée ;
   l'écran n'envoie que des identifiants de ventes et de client. Une vente
   déjà facturée, un événement de formation, une copie ou une commande de
   table sont refusés.
2. `commands::invoice::do_sign_invoice_fiscal` refuse le mode formation,
   prend le verrou de signature, lit le numéro (`<année><séquence>`, sans
   trou) et construit la requête **I** (centre de coût `CUSTOMER`, numéro de
   TVA du client, `fdmRefs` des ventes), envoyée au module de contrôle
   (`signInvoice`).
3. Dans une seule transaction SQLite, après la réponse : archive de
   l'événement I (`fiscal_events`), `invoices`, `invoice_sales`, avance du
   compteur I et, si l'installation a une section `peppol` et que le client
   est belge, la ligne `peppol_deliveries` (document UBL 2.1). Un échec du
   module de contrôle n'écrit rien ; une réponse perdue est renvoyée
   à l'identique (§8).
4. La facture est imprimée sur papier (aucun code QR, aucune signature
   numérique, AM art. 43).
5. La tâche de fond `commands::peppol_queue::run_pass` (au démarrage, à
   intervalle régulier et à chaque facture signée) envoie les documents
   en file : recherche du destinataire (3 s au plus, jamais bloquante),
   envoi au point d'accès, puis `accepted`, nouvel essai plus tard
   (attente de 30 s doublée jusqu'à 30 min) ou `failed` (mis de côté avec
   sa raison). Chaque tentative est ajoutée à `peppol_delivery_log`.

La facture ne dépend que du module de contrôle : sans réseau Peppol, elle
est établie et imprimée, et l'envoi attend dans la base.

## 8. Exception - FDM injoignable en cours de service

**Action utilisateur.** Une coupure réseau brève survient entre deux
commandes.

**Circulation des données.**

1. Le sondage de fond du moteur (`crates/pos-engine/src/background.rs` et
   `commands/fdm_monitor.rs` : toutes les 30 s tant qu'une session est
   ouverte, recul jusqu'à 5 min tant que le FDM ne répond pas) attrape
   la déconnexion et classe l'état comme `connected = false`, gravité
   « bloquante », qu'il communique à l'interface par l'événement
   `fdm-status` ; le voyant FDM du bandeau passe au rouge et un voile
   couvre les écrans de vente.
2. Toute tentative de "Payer" part vers `signing::sign` et échoue sans
   rien écrire (`NotSent`, ligne `pending_signs` à `not_sent`, erreur
   « FDM not connected »).
3. Il n'existe aucune file d'attente hors-ligne : une commande pro
   forma (Événement P), une ouverture de tiroir (F) ou toute autre
   signature est refusée tant que le FDM ne répond pas, et rien n'est
   archivé.
4. Si la coupure survient **après** l'envoi d'une requête (réponse
   perdue : délai dépassé, connexion coupée, HTTP 500, corps illisible),
   la requête reste ouverte dans `pending_signs`. Toute opération de
   signature la renvoie d'abord à l'identique (même corps, même numéro) ;
   le FDM, s'il l'avait signée, renvoie sa réponse avec
   `DUPLICATE_REQUEST` et l'événement est archivé une fois, sous son
   premier numéro, avec ses effets. Si le renvoi est refusé, la ligne
   passe à `refused` et son numéro est libre. Sans réponse, l'opération
   en cours est refusée (`FDM_ANSWER_PENDING`) ; la tâche de fond
   (60 s) renvoie aussi la requête, la caisse se débloque seule.
5. Une fois le FDM à nouveau opérationnel, le voile se referme
   automatiquement et l'opérateur retente l'opération. Un nouvel
   essai est une nouvelle requête (nouveau numéro si la précédente
   n'a pas été signée) : le POS ne réutilise jamais un numéro avec un
   contenu différent.

## 9. Tâche de fond - Envoi différé du ticket numérique

**Déclencheur.** `run_outbox_once` (`crates/pos-engine/src/commands/delivery.rs`)
tourne toutes les 30 secondes (`OUTBOX_INTERVAL`, câblé dans
`crates/pos-engine/src/background.rs`), tant qu'un `digital_ticket` est configuré.

**Circulation des données.**

1. Récupération des lignes `ticket_deliveries` restées bloquées à
   `sending` depuis plus de 90 s (plantage applicatif pendant un
   envoi) → remises à `pending`.
2. Purge RGPD : toute ligne dont l'adresse en clair a plus de 72 h se
   fait effacer son `recipient` (`purge_recipients_older_than`) ; une
   ligne `failed` purgée passe à `purged`.
3. Sélection des lignes `pending` dont `next_attempt_at` est passé
   (ou jamais fixé), par lots de 20.
4. Pour chacune, réclamation atomique (`pending` → `sending`) puis
   reconstruction de l'e-mail à partir de `ticket_text` +
   `verification_url` déjà stockés (même fonction de rendu qu'à
   l'encaissement, `pos_mail::render::build_email`), et appel à
   l'API Scaleway TEM.
5. Sur succès : `ticket_deliveries.status = 'sent'`, adresse en clair
   effacée immédiatement.
6. Sur échec retryable (réseau, 5xx, 429) : `attempts` incrémenté,
   nouvelle échéance programmée (1 min, 5 min, 15 min, 60 min selon le
   nombre d'essais), jusqu'à 5 tentatives au total. Au-delà, ou pour
   une erreur permanente (4xx hors 429), la ligne passe à `failed`
   sans être réessayée davantage.

Aucune de ces étapes ne touche à `fiscal_events` : le ticket fiscal a
déjà été signé et archivé à l'encaissement (§3) ; cette tâche de fond
ne fait que rattraper la remise numérique promise.

## 9 ter. Tâche de fond - Export nocturne (facultatif)

Seulement si la section `export` du `pos.json` du lot signé est renseignée
(`EXPORT_NOCTURNE_FR.md`).

**Déclencheur.** Le réveil donné après un Z réel (§5), un passage
périodique de `crates/pos-engine/src/background.rs` et un passage au
démarrage. Jamais pour un Z de formation.

**Circulation des données.**

1. Sur sa propre connexion SQLite **en lecture seule**, sans le verrou
   de signature ni le verrou des commandes, la tâche lit les Z réels
   plus récents que le dernier exporté (fichier `cursor.json` du répertoire d'export).
2. Pour chaque Z : instantané cohérent de `pos.db` (API Online Backup)
   dans un répertoire de travail, copie statistique des ventes de la
   période (opérateurs pseudonymisés, sans INSZ, nom, PIN ni donnée de
   client), puis chiffrement de l'instantané pour le propriétaire (et
   le producteur, s'il est configuré). L'instantané en clair est
   supprimé aussitôt ; l'export complet est déplacé sous
   `exports/<identifiant>/` (`files/engine/exports/`, jamais sur la
   carte SD).
3. Suppression des exports locaux plus anciens que `keep_days`.
4. Envoi HTTPS des trois fichiers dans l'ordre sauvegarde, copie
   statistique, manifeste, avec le jeton lu dans son fichier et
   l'empreinte SHA-256 de chaque fichier. Sur échec : nouvel essai
   après 1, 2, 4 minutes, jusqu'à 60 minutes.
5. Écriture de l'état d'envoi (`state.json`, `status.json`), lu par
   l'écran « Export nocturne » du Gérant, par `export_status`.

Aucune de ces étapes n'écrit dans `pos.db` : ni `fiscal_events`, ni
compteur, ni requête au FDM.

## 9 bis. Commande en ligne (plateforme ou webshop)

Seulement si les commandes en ligne sont activées pour l'installation
(`COMMANDES_EN_LIGNE_FR.md` §2).

**Déclencheur.** `pos_pili_api::poller::run_loop` tire de pili-api, le
serveur Pili (`GET /orders?after=<curseur>`), les commandes changées
depuis le dernier curseur (`pili_api_sync.order_seq`), toutes les 30
secondes (`POLL_INTERVAL`), au démarrage et sur « Actualiser les
commandes » (`pull_online_orders`). La caisse ne parle ni à HubRise ni
aux plateformes. Une commande illisible est gardée dans
`pili_api_failed_orders` et le curseur avance.

**Circulation des données.**

1. Réception : ligne `orders` (`source` = canal, `is_fiscal = 0`, ouverte par l'identité système)
   et ligne `webshop_orders` (`fiscal_state = 'pending'`), lignes
   rapprochées du menu dans `lines_json`. Statut `received` mis en
   file pour pili-api (`hubrise_outbox`, nom historique). Rien n'est
   envoyé au FDM.
2. Acceptation par un employé (`do_accept_webshop_order`) : réservation
   `pending` → `signing`, écriture des lignes dans le journal
   `order_entries`, puis :
   - commande payée : `signSale` (N), paiement `APP` ou `ONLINE`,
     `costCenter` `PLATFORM` ou `WEBSHOP`, remises en `priceChanges` ;
     ticket de caisse TVA imprimé ;
   - commande à payer : `signOrder` (P) avec le même `costCenter`.
3. Dans la transaction qui archive l'événement (`fiscal_events`) :
   `webshop_orders.fiscal_state` = `signed_n` ou `signed_p`,
   `orders.is_fiscal = 1`, statut `accepted` mis en file pour pili-api.
4. Commande à payer, à la remise : `signSale` (N) avec le même
   `costCenter`, paiement encaissé à la caisse ; statut `completed`.
5. `pos_pili_api::outbox::run_loop` envoie les statuts en file à
   pili-api (`PATCH /orders/{id}`), dans l'ordre par commande, avec
   nouvelles tentatives, puis les produits épuisés (`PUT /inventory`).
   Un refus est envoyé avec son motif (`out_of_stock`, `too_busy`,
   `closed` ou aucun) ; rien n'est signé.

Si le FDM échoue à l'étape 2, la commande revient à `pending` et rien
n'est mis en file.

## 9 quater. Tâche de fond - Alertes du propriétaire (facultatif)

1. Si le propriétaire a activé la fonction et qu'un jeton de robot est configuré, une boucle propre au moteur relit
   les réglages (`owner_settings`) toutes les 30 secondes et observe l'état déjà connu de la caisse : réponse
   du module fiscal, imprimantes et terminal de carte (contrôle toutes les 5 minutes, jamais pendant une vente, une
   impression ou un paiement), période comptable ouverte après l'heure limite, commandes en ligne en attente.
2. Pour une situation qui s'ouvre, dure ou se résout, la boucle compose un court texte sans donnée personnelle ni
   montant (`crates/pos-engine/src/alerts/text.rs`), l'envoie en HTTPS à `api.telegram.org` sans tenir le verrou de
   signature ni celui de la base, et écrit une ligne dans `owner_alert_log` (envoyé, échec ou retenu).
3. La boucle ne signe rien, n'écrit aucun événement fiscal et n'attend jamais : un message qui n'arrive pas n'a aucun
   effet sur une vente, un ticket ou un Z. Au plus 20 messages par heure.

## 9 quinquies. Tâche de fond - Synchronisation de la carte avec pili-api

Seulement si la section `pili_api` de `pos.json` est configurée, que les
commandes en ligne soient activées ou non (`COMMANDES_EN_LIGNE_FR.md` §8).
Aucun événement fiscal, aucune donnée de client.

**Déclencheur.** Le passage de `pos_pili_api::outbox::run_loop` toutes les
30 secondes, réveillé aussi par un enregistrement de l'éditeur ; ou
« Synchroniser le menu » (`sync_catalog_now`, Gérant).

**Circulation des données.**

1. Modification à la caisse (éditeur, allergènes), sur toute
   installation, avec ou sans la section `pili_api` : dans la même
   transaction que l'écriture de la carte et de `menu_change_log`, une
   ligne par champ changé dans `catalog_changes` (`origin = 'pos'`,
   auteur : le nom du Gérant) et son état `pending` dans
   `catalog_change_state` ; `catalog_field_clock` retient la dernière
   modification du champ. Les étapes suivantes n'ont lieu qu'avec la
   section `pili_api`.
2. Première synchronisation (`catalog_sync_cursor.baseline`) :
   `GET /catalog` ; sans carte chez pili-api, `PUT /catalog` de toute la
   carte avec un `export_id` (gardé dans `catalog_sent_exports` avec
   l'empreinte SHA-256) ; avec une carte, fusion de celle-ci d'abord.
3. Envoi : `POST /catalog/changes`, 200 changements au plus par requête,
   du plus ancien au plus récent ; chaque réponse fixe l'état final
   (`applied`, `superseded`, `invalid`). Hors ligne, rien ne part et les
   changements attendent.
4. Réception : `GET /catalog/changes?after=<curseur>`. Chaque changement
   est inscrit dans `catalog_changes` (`origin = 'dashboard'`) et jugé
   contre `catalog_field_clock` ; s'il gagne, il est écrit dans la carte
   avec les contrôles et les requêtes de l'éditeur, mais sans contrôle
   de droits de la caisse (le changement est autorisé par le compte du
   restaurant sur le tableau de bord pili-api), avec une ligne
   `menu_change_log` (`changed_by` = `pili-api:<auteur>`) ou
   `allergen_change_log`. Le curseur (`catalog_sync_cursor.changes_version`)
   n'avance qu'une fois la page inscrite.
5. Si un changement a été écrit, les commandes en ligne encore « à
   vérifier » sont rapprochées à nouveau de la nouvelle carte
   (`pos_hubrise::webshop::re_resolve_pending`, écriture de
   `webshop_orders`, jamais une commande signée), comme après un
   enregistrement à la caisse ; puis l'événement `menu-changed` fait
   relire la carte à l'écran.

Rien n'est écrit dans `orders`, `order_lines`, `order_entries`,
`fiscal_events` ni `pending_signs` (le rapprochement de l'étape 5 lit
seulement le contenu reçu d'une commande en ligne non signée,
`orders.raw_hubrise_json`) : une commande ouverte, un événement signé et
un ticket ne changent pas (AM du 29 avril 2024, art. 44).

## 10. Récapitulatif de persistance

| Action | Tables touchées |
|---|---|
| Login | `users` (lecture) |
| Pointage entrée/sortie | `staff_shifts` (ouverture / clôture), `fiscal_events` (append S) |
| Pointage par badge | `staff_shifts` (ouverture / clôture), `fiscal_events` (append S), `badge_scans` (append) ; `staff_badges` (lecture) ; fichier `badge.key` (lecture) |
| Lier / retirer un badge, régler le lecteur | `staff_badges` (insertion, ou une seule date de retrait), `badge_log` (append), `badge_settings` (mise à jour) |
| Ajout ligne commande | `orders` (insert/update), `order_lines` (insert) |
| Envoi cuisine | `fiscal_events` (append P), `order_entries` (lignes marquées envoyées), `order_lines.kitchen_note_printed` (note imprimée) |
| Note de cuisine | `order_lines.kitchen_note` (mise à jour locale, aucun événement) |
| Paiement | `fiscal_events` (append N), `payments` (insert), `orders` (close), `fiscal_counters` (advance N) |
| Rapport X | `fiscal_events` (append R, `ReportTurnoverX`) |
| Rapport Z | `fiscal_events` (append R, `ReportTurnoverZ` + `ReportUserZ`), `z_reports` (insert), fichier de backup DB (7 conservés) |
| Facture B2B | `fiscal_events` (append I), `invoices` et `invoice_sales` (insert), `fiscal_counters` (advance I), `peppol_deliveries` (insert si Peppol) ; `peppol_delivery_log` (append à chaque tentative d'envoi) |
| Remboursement | `fiscal_events` (append N M111/M112 référençant l'original) |
| Vente d'un bon cadeau | `fiscal_events` (append N), `payments` (insert), `gift_vouchers` (insert) et `gift_voucher_movements` (append `issue`), `gift_voucher_prints` (append à l'impression) |
| Paiement avec un bon | `fiscal_events` (append N), `payments` (insert, méthode `other`), `gift_voucher_movements` (append `redeem`) |
| Réglage d'une fonction du propriétaire | `owner_settings` (mise à jour), `owner_settings_log` (append) |
| Alerte du propriétaire | `owner_alert_log` (append) |
| Pesée | `scale_weighings` (append), `order_lines` et `order_entries` (insert) ; `scale_check_log` (append) à chaque étape du contrôle |
| Temps d'une ligne, « Envoyer la suite » | `order_line_courses`, `order_course_releases` (insert), `kitchen_slip_entries` (append après impression) ; aucun `fiscal_events` propre au temps |
| Saisie des allergènes d'un produit | `menu_item_allergens` ou `modifier_allergens`, `allergen_declarations`, `allergen_change_log` (append) ; `catalog_changes` (append) et `catalog_change_state` (insert `pending`), `catalog_field_clock` |
| Modification de la carte (éditeur) | `categories`, `menu_items`, `modifier_groups`, `modifiers`, `translations` (insert/update), `menu_change_log` (append) ; `catalog_changes` (append), `catalog_change_state` (insert `pending`), `catalog_field_clock` |
| Synchronisation de la carte (tâche de fond, §9 quinquies) | `catalog_change_state` (état final), `catalog_sync_cursor`, `catalog_known_keys`, `catalog_sent_exports` ; modification reçue : `catalog_changes` (append), la carte et `menu_change_log` (append) comme une modification de l'éditeur (allergènes : `allergen_change_log`) ; après un passage qui a écrit, `webshop_orders` (commandes « à vérifier » rapprochées à nouveau, jamais une commande signée) ; jamais `orders`, `order_lines` ni `fiscal_events` |
| Ouverture tiroir (F-WAR) | `fiscal_events` (append F) |
| Mouvement caisse | `fiscal_events` (append F) ; aucune ligne `payments` n'est écrite |
| Ticket signé avec support numérique | `ticket_deliveries` (append, même tx que `fiscal_events`) |
| Impression d'un original (vente, remboursement, ou rattrapage) | `original_prints` (une ligne, jamais deux, par événement) |
| Envoi/réessai/purge du ticket numérique (tâche de fond) | `ticket_deliveries` (écriture des colonnes de statut, jamais `fiscal_events`) |
| Export nocturne (tâche de fond, facultative) | Aucune table : lecture seule de `pos.db` ; écriture de fichiers sous `exports/` uniquement |
| Import du lot de configuration signé (§11) | Aucune table, sauf le chargement de `seed.sql` dans une base qui n'existe pas encore ; fichiers sous `provisioning/` |
| Export du Gérant pour le SPF (§12) | Aucune table : une copie cohérente de `pos.db` ; fichiers écrits sur le support amovible |

Toute signature s'exécute sous un seul verrou. Une transaction SQLite
unique, ouverte après la réponse du FDM, englobe l'avance du compteur,
l'archivage de l'aller-retour FDM, la clôture de la ligne
`pending_signs` et tout effet de bord sur la commande. Soit tout
commit, soit tout rollback ; si le rollback suit une signature réussie,
la ligne `pending_signs` reste ouverte et l'opération suivante archive
l'événement.

## 11. Installation - Import du lot de configuration signé

**Action.** À l'installation, ou pour changer la configuration, l'installateur
choisit dans le sélecteur de fichiers le dossier du lot (clé USB ou carte SD).
Le lot contient `pos.json`, les fichiers qu'il nomme (jeton du FDM, matériel
mTLS, clés publiques et jeton de l'export), éventuellement `seed.sql`,
`MANIFEST.json` et sa signature `MANIFEST.json.minisig`.

**Circulation des données** (`docs/android/APP.md` §3) :

1. Le moteur est fermé, puis le dossier est copié dans
   `provisioning/staging-<millis>` du stockage privé, avec des limites
   (fichiers ordinaires, noms simples, profondeur, nombre et taille bornés,
   aucun lien symbolique).
2. `verifyBundle` vérifie la signature minisign du manifeste avec la clé
   publique intégrée à l'APK, puis la taille et le SHA-256 de chaque fichier ;
   un fichier non listé est refusé. Sans clé publique, tout lot est refusé.
3. `checkConfigBundle` relit `pos.json` (section `export` comprise).
4. `seed.sql` n'est chargé (`installInitDb`) que dans une base qui n'existe
   pas encore ; le moteur le refuse dès que la base contient un événement fiscal.
5. Le dossier devient `provisioning/bundle/` et `record.json` du dossier `provisioning/`
   garde le deviceId, le SHA-256 du manifeste et l'heure ; le moteur est rouvert.
   À chaque démarrage, avant d'ouvrir le moteur, l'application compare le
   numéro de série lu par le propriétaire de l'appareil à celui de
   `record.json` : s'ils diffèrent, le moteur n'est pas ouvert
   (`docs/android/APP.md` §3, `PLATEFORME_ANDROID_FR.md` §4).

Un échec à une étape garde le lot précédent et ne laisse aucun dossier
temporaire. Cette étape n'écrit aucun événement fiscal et n'appelle pas le FDM.

## 12. Contrôle - Export des données pour le SPF Finances (Art. 16 et 102)

**Action utilisateur.** Un Gérant ouvre « Export pour le SPF » des réglages, branche une
clé USB ou une carte SD, choisit un dossier et lance l'export
(`SECURITE_BD_FR.md` §8).

**Circulation des données** (`docs/android/PLATFORM.md` §7) :

1. Contrôles à chaque lancement : le support est monté, le moteur prêt,
   l'utilisateur est Gérant (`getCurrentUser`), aucune commande ni vente à
   emporter ouverte (`listOpenOrders`, `listOpenTakeaways`). Sinon rien n'est écrit.
2. Le moteur produit une copie cohérente de `pos.db` (`backupDatabase`, API
   Online Backup) ; elle reste dans `files/engine/backups/`.
3. Sont copiés dans `pili-export-<date>-<heure>-<deviceId>` : cette copie, les 7
   sauvegardes les plus récentes, les journaux, le journal d'audit de la
   plateforme, `identity.json` (empreintes de l'application), `LISEZMOI.txt`.
   Les copies de l'export nocturne (`exports/`) n'en font pas partie.
4. Chaque fichier est lu par blocs de 1 Mio, haché en SHA-256, écrit, synchronisé,
   relu et haché à nouveau ; une différence fait échouer l'export.
   `MANIFEST.sha256` est écrit en dernier.

L'export n'écrit aucune table de `pos.db`, ne signe rien et ne supprime rien,
ni sur le support ni dans le terminal.
