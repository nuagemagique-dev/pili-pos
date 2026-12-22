# Service en plusieurs temps : fonction retirée

La fonction « Service en plusieurs temps » (entrées, plats, desserts envoyés en cuisine l'un après l'autre, bouton
« Envoyer la suite ») a été **retirée de la version 1.0.3**. Aucun écran, aucune commande du moteur et aucun ticket ne
la propose plus. « Envoyer en cuisine » imprime toutes les lignes nouvelles d'une commande en une fois.

C'était une fonction de cuisine, non fiscale et éteinte par défaut : son retrait ne change aucune demande signée,
aucun ticket de T.V.A. et aucun rapport.

## Données

Les trois tables de la migration 62 (`order_line_courses`, `order_course_releases`, `kitchen_slip_entries`,
*SCHEMA_BD_FR.md*) restent dans la base, parce qu'une migration appliquée n'est jamais modifiée. Le moteur ne les lit
plus et n'y écrit plus. Un ancien réglage `courses` dans `owner_settings` est ignoré.

Cette annexe est conservée pour garder la numérotation du dossier.
