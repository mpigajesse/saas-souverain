| Scénario | Passages | PASS | Interruption médiane | Pire | Retour le plus long | Confirmées | Perdues |
|---|---|---|---|---|---|---|---|
| coupure_primaire | 2 | 0 | 5,2 s | 5,2 s | 11,8 s | 1613 | 0 |
| isolement_primaire | 2 | 2 | 5,3 s | 5,6 s | 11,9 s | 2674 | 0 |
| veille_primaire | 2 | 0 | 14,1 s | 14,2 s | 11,8 s | 2539 | 0 |
| replique_en_retard | 2 | 2 | — | — | 11,9 s | 1193 | 0 |
| extinction_generale | 2 | 2 | — | — | 14,9 s | 802 | 0 |
| extinction_decalee | 2 | 2 | — | — | 11,7 s | 802 | 0 |
| redemarrage_temoin | 2 | 2 | 0,1 s | 0,1 s | 1,0 s | 2142 | 0 |
| rest_fige | 2 | 2 | 0,1 s | 0,1 s | 0,9 s | 1984 | 0 |

Passages non réussis :

- `coupure_primaire-003` : FAIL — interruption 5.15 s, seuil 5.0 s
- `veille_primaire-006` : FAIL — interruption 14.14 s, seuil 8.0 s
- `coupure_primaire-012` : FAIL — interruption 5.18 s, seuil 5.0 s
- `veille_primaire-016` : FAIL — interruption 14.15 s, seuil 8.0 s
