# Éditeur de carte à l'écran

Annexe du dossier de certification de la version 1.0.0. Elle décrit l'éditeur de carte : un
gérant crée et modifie les catégories, les produits, les groupes d'options et les options
directement à la caisse, même hors ligne. Quand la section `pili_api` est configurée, la même
carte se modifie aussi dans le tableau de bord pili-api, et les deux côtés se synchronisent
(§4 bis). Elle complète les §3 à §5 de
*MANUEL_PROGRAMMATION_FR.md*. La fonction n'a **aucun effet fiscal** : elle ne
produit aucun événement, ne touche à aucun compteur et ne modifie ni un ticket, ni un rapport,
ni une commande en cours (voir le §4).

## 1. Parcours du gérant

1. Dans **Config**, le panneau **« Carte »** (réservé au gérant) ouvre l'écran
   **« Édition de la carte »**. Sur la caisse portable, la même fonction est la ligne
   **« Carte »** de la liste des réglages.
2. Trois colonnes : les catégories, les produits de la catégorie choisie, et le formulaire de
   l'élément choisi. Les éléments masqués sont grisés et portent la mention « Masqué ».
3. **Catégorie** : noms par langue, couleur, ordre, visible ou masquée ; avec le service en plusieurs temps
   actif, le **temps** de la catégorie (Direct, Entrées, Plats, Desserts).
4. **Produit** : noms par langue, catégorie, prix (pavé numérique), code de TVA sur place et à
   emporter (A, B, C, D, X), code du menu, prix libre, envoi en cuisine, ordre, visible ou
   masqué. Un produit neuf doit d'abord être enregistré avant de recevoir des options.
5. **Groupe d'options** : noms, minimum et maximum de choix (le maximum est au moins 1 et au
   moins égal au minimum), ordre, visible ou masqué.
6. **Option** : noms, supplément de prix, ordre, visible ou masquée.
   **Allergènes** (produit et option) : les 14 allergènes de l'annexe II du règlement (UE) n° 1169/2011, un toucher
   passant de « aucun » à « contient » puis à « peut contenir », et un interrupteur « déclaré » (une liste vide
   déclarée n'est pas une absence de déclaration). Le même bouton **Enregistrer** écrit l'élément, puis ses
   allergènes (et le temps d'une catégorie) ; un élément neuf s'enregistre d'abord. Voir *ALLERGENES_FR.md* et
   *SERVICES_CUISINE_FR.md*.
7. **Enregistrer** applique la modification ; **Annuler** referme le formulaire. Le bouton
   **« Historique »** liste les modifications : nature, élément, auteur, date et champs changés.

Saisie du texte : clavier du système, y compris pour le chinois. Les textes existent en français,
anglais et chinois.

## 2. Règles appliquées par le moteur

| Règle | Comportement |
|---|---|
| Droits | À la caisse, toutes les écritures sont réservées au gérant (profil administrateur). Lire la carte d'édition et l'historique est aussi réservé au gérant. Une modification reçue du tableau de bord pili-api passe par les contrôles de l'éditeur mais par aucun contrôle de droits de la caisse : elle est autorisée par le compte du restaurant sur le tableau de bord, pas par un rôle de la caisse (§4 bis). |
| Pas de verrou | La carte reste modifiable à la caisse, même hors ligne. Avec la section `pili_api`, chaque modification part vers pili-api et celles du tableau de bord sont appliquées à la caisse, champ par champ, la dernière modification l'emportant (§4 bis). |
| Fiche modifiée entre-temps | L'enregistrement envoie l'élément tel que le formulaire l'a chargé (`base`) : seuls les champs changés dans le formulaire sont écrits. Un champ changé aussi entre-temps (par le tableau de bord) est refusé, `menu_changed_meanwhile`, rien n'est écrit et la fiche est rechargée. Une modification reçue pendant l'édition ne recharge pas la fiche : un bandeau le signale, avec un bouton « Recharger la fiche ». Sur la caisse portable, le refus est fait par le moteur et la fiche envoie déjà sa `base` ; le bandeau et le rechargement automatique de la fiche sont À effectuer (`docs/android/phases/CATALOG_SYNC_KOTLIN.md` §4). |
| Parent fixe | Un groupe d'options reste sur son produit et une option dans son groupe : `menu_parent_fixed`. |
| Validation | Le nom dans la langue fiscale de l'établissement est obligatoire (les autres sont facultatifs) ; code de TVA parmi A, B, C, D, X ; prix de 0 à 999 999 centimes ; supplément d'option positif ou nul ; minimum et maximum cohérents. Refus : `menu_invalid` avec le champ en cause (`field=`) ; élément ou parent inconnu : `menu_not_found`. |
| Aucune suppression | Un élément n'est jamais supprimé : il est masqué (`active = 0`). Les commandes et les ventes déjà enregistrées continuent de le référencer. |
| Atomicité | Une modification écrit la ligne, ses traductions et la ligne du journal dans une seule transaction. Une modification qui ne change rien n'écrit rien. |
| Lignes système | Les lignes dont l'identifiant externe commence par `pili:` (la catégorie et le produit système « Bon cadeau », *BONS_CADEAUX_FR.md*) n'apparaissent dans aucune liste de l'éditeur, ne peuvent être ni renommées, ni modifiées, ni activées, et la commande des allergènes les refuse comme inconnues. |
| Allergènes et temps | La saisie locale des allergènes est réservée au gérant. Le temps d'une catégorie n'est écrit que si le service en plusieurs temps est actif. |
| Options à la vente | Un produit propose le choix d'options dès qu'il possède au moins un groupe actif contenant au moins une option active (indicateur `has_modifiers`). |

## 3. Journal

Chaque création et chaque modification est ajoutée à la table `menu_change_log` : type
d'élément (`category`, `product`, `modifier_group`, `modifier`), identifiant, action
(`create` ou `update`), la ligne avant et après en JSON (noms par langue compris), l'auteur
(numéro INSZ du Gérant, ou `pili-api:...` pour une modification reçue, §4 bis) et la date. La table est en ajout seulement : des déclencheurs
(`menu_change_log_no_update`, `menu_change_log_no_delete`) refusent toute modification et toute
suppression.

Requête de contrôle du journal :

```sql
SELECT changed_at, changed_by, entity_type, entity_id, action, before_json, after_json
FROM menu_change_log ORDER BY id;
```

## 4. Argument de l'article 44 de l'arrêté ministériel du 29 avril 2024

Une ligne de commande conserve, au moment où elle est ajoutée, un instantané du nom, du prix
unitaire, de l'étiquette de TVA et du département. L'événement signé et son archive JSON
contiennent ces valeurs, pas une référence vers la carte. Modifier le prix, le nom ou le code
de TVA d'un produit ne change donc ni une commande ouverte, ni un événement signé, ni un ticket
réimprimé, ni un rapport X ou Z déjà émis : seules les lignes ajoutées après la modification
utilisent les nouvelles valeurs. Le test `art_44_an_edit_never_changes_an_open_order_or_a_signed_event` le démontre : il ouvre
une commande, y ajoute deux Maki saumon à 6,50 EUR (TVA B), signe le pro forma, puis change le
nom, le prix (9,90 EUR) et la TVA du produit ainsi que le nom de la catégorie. Il vérifie que
les lignes déjà saisies sont intactes, que l'événement P signé est identique octet pour octet,
que la vente N signée ensuite porte encore le nom, le département, le prix unitaire, l'étiquette
de TVA et le total d'origine, et qu'une nouvelle commande utilise bien les nouvelles valeurs.

Un cas particulier concerne les rapports X et Z. Le nom du département d'une vente est celui de
la catégorie **au moment où la ligne a été ajoutée** (instantané ci-dessus) ; le rapport regroupe
les ventes par identifiant **et** par nom de département. Si un gérant renomme une catégorie
au milieu d'une période comptable, les ventes de cette catégorie faites avant et après le
changement apparaissent donc sur **deux lignes du même identifiant de département** (l'ancien
et le nouveau nom) dans les rapports X et Z de la période. Les montants et les totaux ne
changent pas : seule la ventilation par nom est scindée. Recommandation d'exploitation : renommer
une catégorie après le rapport Z, jamais en cours de période.

## 4 bis. Modifications reçues du tableau de bord pili-api

Toute installation inscrit chaque modification faite à la caisse (éditeur, allergènes), un champ
par ligne, dans le journal `catalog_changes` (ajout seul), avec `catalog_change_state` et
`catalog_field_clock`, dans la transaction de la modification, avec ou sans la section
`pili_api` de `pos.json`. L'auteur inscrit est le nom du Gérant (`users.name`).

Avec la section `pili_api`, que les commandes en ligne soient activées ou non :

- ces modifications sont envoyées à pili-api toutes les 30 secondes ; hors ligne, elles
  attendent ;
- les modifications faites dans le tableau de bord sont lues au même rythme et appliquées
  **avec les contrôles de l'éditeur** : langue fiscale obligatoire, 60 caractères par nom,
  prix de 0 à 999 999 centimes, code de TVA parmi **A, B, C, D, X**, code de produit unique
  parmi les produits actifs, jamais à la fois prix libre et vente au poids, parent fixe ;
  mêmes requêtes d'écriture. Une modification refusée par ces contrôles n'est pas appliquée :
  elle est inscrite `invalid` avec son motif ;
- pour chaque champ, la dernière modification l'emporte (horloge par champ,
  `catalog_field_clock`) ; la perdante est inscrite `superseded` et n'est pas appliquée ;
- les lignes système (`pili:`, produit « Bon cadeau ») ne sont jamais envoyées et toute
  modification reçue à leur sujet est refusée ; l'état « épuisé » n'est pas synchronisé ainsi.

**Autorisation.** Une modification reçue ne passe par aucun contrôle de droits de la caisse :
aucun rôle de la caisse (Gérant, caissier, serveur) ne l'autorise. Elle est autorisée par le
compte du restaurant sur le tableau de bord pili-api, qui l'envoie avec le jeton de la caisse.
Son auteur est un texte libre donné par pili-api (60 caractères gardés), pas un utilisateur de
la caisse.

Champs qu'une modification reçue peut fixer (`crates/pos-engine/src/commands/menu_remote.rs`) :

| Élément | Champs |
|---|---|
| Catégorie | noms par langue (`names.<langue>`), ordre (`sort_order`), visibilité (`active`) ; création |
| Produit | noms par langue, prix (`price_cents`), code de TVA sur place (`vat_eat_in`) et à emporter (`vat_takeaway`), catégorie (`category_key`), ordre, visibilité (`active`), présence à la caisse (`on_pos`), envoi en cuisine (`kitchen`), prix libre (`open_price`), vente au poids (`sold_by_weight`), code de produit (`code`), allergènes ; création (produit ou frais, avec ses groupes et options) |
| Groupe d'options | noms par langue, minimum (`min`), maximum (`max`, au moins 1), ordre, visibilité ; création. Le produit du groupe ne change pas (`item_key` refusé) |
| Option | noms par langue, supplément (`price_cents`), ordre, visibilité, allergènes ; création. Le groupe de l'option ne change pas (`group_key` refusé) |

Effets à connaître :

- **Code de TVA sur place et étiquette à emporter.** Si le code de TVA sur place change sur un
  produit qui n'a pas de code à emporter propre, l'ancien code est inscrit comme code à emporter
  (`vat_code_takeaway`) : le code qui s'applique à emporter reste celui que pili-api détient
  (un champ séparé chez lui). La même écriture change donc deux colonnes, dans une seule ligne
  de `menu_change_log`.
- **Vente au poids.** `sold_by_weight` change la façon dont les ventes **suivantes** du produit
  sont signées : la ligne vient de la balance et est signée avec `quantityType` `KILOGRAM` (sans
  section `scale` dans `pos.json`, le produit n'est plus vendable). Retirer la vente au poids
  efface la tare. Une ligne déjà dans une commande ouverte reste à la pièce : la vente la signe
  `PIECE`, à son prix, quantité modifiable ; un nouvel ajout du produit est refusé
  (`line_needs_scale`). Test : `a_remote_weight_or_free_price_switch_leaves_an_open_line_by_the_piece`.
- **Prix libre.** `open_price` impose la saisie d'un prix aux lignes ajoutées ensuite ; une ligne
  déjà saisie garde son prix (même test).

Journal des modifications reçues :

- carte : une ligne de `menu_change_log` par écriture, auteur `pili-api:<auteur>` ;
- allergènes : `allergen_change_log` (source `catalog`), même auteur, pas `menu_change_log` ;
- deux auteurs sont donnés par la caisse elle-même : `pili-api:pili-api` (la valeur gagnante
  qu'une réponse de pili-api à un envoi rapporte) et `pili-api:pili-api snapshot` (la fusion de
  la carte que pili-api détenait déjà, à la première synchronisation ou après une remise à zéro
  de son flux).

Pour la caisse, une modification reçue a les mêmes effets sur les données qu'une modification
du même champ dans l'éditeur : journalisée, en ajout seul, sans aucun effet sur une ligne de
commande, un événement signé ou un ticket (§4, article 44). Le prix, les codes de TVA et les
champs ci-dessus peuvent changer depuis le tableau de bord ; seules les lignes ajoutées ensuite
utilisent les nouvelles valeurs.

Requête de contrôle des modifications reçues :

```sql
SELECT changed_at, changed_by, entity_type, entity_id, action, before_json, after_json
FROM menu_change_log WHERE changed_by LIKE 'pili-api:%' ORDER BY id;
```

## 5. Tests

| Test | Ce qu'il démontre |
|---|---|
| `crates/pos-engine/tests/menu_editor.rs` | Création et modification des quatre éléments, codes de refus avec le champ, langue fiscale obligatoire, éléments inconnus, journal avant/après et immuable, indicateur `has_modifiers`, options vendues au nouveau prix, droits, article 44. |
| `crates/pos-engine/tests/pili_api_catalog_pull.rs` | Modifications du tableau de bord : mêmes contrôles que l'éditeur (lettre de TVA inconnue refusée), journal `pili-api:<auteur>`, dernière modification gagnante, lignes système refusées, commande ouverte et événement signé inchangés, ligne ouverte restée à la pièce après un passage à la vente au poids ou au prix libre ; fiche restée ouverte : seuls ses champs changés sont écrits, un champ changé des deux côtés est refusé. |
| `crates/pos-engine/tests/pili_api_catalog_sync.rs` | Journal des modifications de la caisse et envoi à pili-api (hors ligne compris, commandes en ligne coupées comprises), produit « Bon cadeau » jamais envoyé, commande ouverte et événement signé inchangés. |
| `crates/pos-engine/tests/access_control.rs` | Les six commandes sont réservées au gérant. |
| `crates/pos-engine/tests/error_codes.rs` | Les codes `menu_invalid` et `menu_not_found` sont listés et bien formés. |
| `crates/pos-db` (`migrate`) | La migration 42 est ajoutée ; le journal refuse update et delete. |
| `ui/e2e/menu-editor.spec.ts` | Parcours Vue : panneau, droits, saisie au clavier, chinois, groupes et options, refus, historique, lecture seule. |
| Tests Android (`feature/settings/menu/`) | Mêmes règles sur la caisse portable, plus captures de référence. |

Aucun cas du jeu d'essais de l'administration n'est concerné : aucun événement n'est produit
par l'éditeur.

## Captures d'écran

Les écrans de cette fonction sont les captures A183 (panneau « Édition de la carte »), A184 (fiche produit), A185 (allergènes de la fiche), A186 (enregistrement) et A187 (fiche catégorie) de *CAPTURES_ECRAN_FR.pdf*.
