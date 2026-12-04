# Résultats de la campagne de viabilité

Deux parties : ce que le laboratoire a déjà montré, puis le tableau à remplir sur le banc (une machine et un VPS).

## 1. Laboratoire `ha-lab`, 2026-12-04

Un seul PC Windows, Docker Desktop, trois machines **simulées par des conteneurs** (2 PostgreSQL et un témoin).
Ni vrai disque, ni vrai réseau, ni vraie coupure d'alimentation : ces chiffres disent si le code est juste,
pas ce que vivra une PME. Preuves : [`preuves/2026-12-04/`](preuves/2026-12-04/).

| Scénario | Mesure | Avant (`392079f`) | Corrigé (`eecc04f`) | Seuil |
|---|---|---|---|---|
| `replique_en_retard` (V2) | Écritures confirmées perdues | **306 sur 408** (1 passage) | **0 sur 1 209** (3 passages) | 0 |
| `rest_fige` (V12) | Bascules non demandées | 1 en 2 passages | 0 en 5 passages | 0 |
| `coupure_primaire` (V1) | Interruption, médiane et pire | 5,9 s et 8,1 s (5 passages) | **5,2 s et 5,2 s** (5 passages) | 5 s |
| `isolement_primaire` (V3) | Interruption, médiane et pire | 5,0 s et 5,7 s (5 passages) | 6,3 s et 7,2 s (5 passages) | 8 s |

Sur le code corrigé : 0 écriture perdue sur 18 114, en 19 passages. C'est peu : cela ne prouve pas que la perte est impossible.

### Ce qu'il faut en retenir

1. **V2 est corrigé.** Une réplique revenue seule avec des données anciennes prenait la place du primaire. Elle ne le fait
   plus ; en échange, le service reste arrêté jusqu'au retour de l'ancien primaire. C'est voulu.
2. **V1 ne tient pas le seuil : 1 passage sur 5.** Les autres dépassent de 0,2 s. Environ 2 s viennent de Patroni, qui interroge
   la machine morte avant de promouvoir l'autre. Le seuil n'a pas été déplacé : c'est la décision 5 du [README](README.md).
3. **V3 est plus lent qu'avant, d'environ 1,3 s.** C'est le prix d'une garde qui ne dépend plus de l'horloge des machines
   (ADR-006, décision 6). La marge sous 8 s est mince : à surveiller sur les VM.
4. **Le premier correctif seul n'améliorait pas V1** (`b71fa6a` : médiane 8,0 s). Il restait un verrou gardé par la machine
   qui tombait, déjà présent avant. `eecc04f` le rend après la pause de 30 s (ADR-006, décision 7).

### Ce qui n'a pas été mesuré

La série mélangée (`tout`) a été interrompue au 2ᵉ de ses 16 passages : le PC manquait de mémoire. Le seul passage terminé
est un isolement, PASS en 7,1 s.

| Scénario | État sur le code corrigé |
|---|---|
| `veille_primaire`, `redemarrage_temoin`, `extinction_generale`, `extinction_decalee` | **jamais mesurés** : commence par eux |
| `calme` | jamais lancé sur une longue durée |
| Pile PME complète (nœud, relais, application) pendant une panne | hors du laboratoire |

### Autres relevés, à lire avec prudence

Faits avant le pilote, avec les scénarios de `ha-lab/chaos.sh` : `preuves/v2-avant.txt`, `rest-lent-avant.txt` (échecs de
l'ancien code), `apres-tour1.txt` et `durees-avant-apres.txt` (correctif partiel, pas la version finale).
Dans `apres-tour1.txt`, le dernier échec « conteneur app introuvable » vient du laboratoire lancé sans l'application.

## 2. Ce que l'on sait des autres tests

« Mesuré » : constaté une fois, sur une version plus ancienne. « Lu » : déduit du code. Rien de tout cela ne remplace ton essai.

| Test | Attente | Base |
|---|---|---|
| V4 Perte totale | impossible si `/amane/admin/recuperation` n'a pas été configurée | mesuré |
| V5 Canari chez l'éditeur | devrait tenir | mesuré |
| V6 Application malveillante | côté serveur : devrait tenir ; **par le navigateur : échec** (aucune règle CSP) | mesuré |
| V7 Voisin de réseau | **échec** : les noms des clés de secrets se listent sans identifiant | mesuré, aucune valeur lue |
| V8 Machine volée | dépend du chiffrement du disque ; la révocation ne change la clé que sur une machine | lu |
| V9 Utiliser sans payer | expiration : devrait tenir ; **portail bloqué : aucun effet** | lu |
| V10 Copier le logiciel | possible en moins d'une minute | mesuré |
| V11 Télécharger sans être client | possible avec le digest par le registre HTTP ; devrait être refusé avec `REGISTRE_TLS=True` et `REGISTRE_HTTP=127.0.0.1:5000` (`INSTALLATION.md`) | mesuré sans ces réglages, puis lu |
| V13 Redémarrages | un témoin Linux n'est **pas** revenu seul après un redémarrage (etcd sans réseau) | mesuré, cause non prouvée |
| V14 Charge | `ss-node` monte à environ 1 Go pour 20 envois de 50 Mo ; listmonk gelé par une centaine de demandes simultanées, `/health` répond toujours 200 | mesuré, sans cluster |

V4 et V7 ont des corrections sur `correctifs-securite` : voir [`BILAN-ET-FUSION.md`](BILAN-ET-FUSION.md).

## 3. À remplir : le banc, une machine et un VPS

Version testée : `________` · Machine : `________` (processeur, disque, mémoire) · VPS : `________` · Dates : `________`

| Test | Passages | Pire valeur | Verdict | Preuve |
|---|---|---|---|---|
| V1 Courant coupé sur le primaire | /50 | | | |
| V2 Réplique en retard | /20 | | | |
| V3 Isolement | /30 | | | |
| V3 Veille | /30 | | | |
| V4 Perte totale | /1, puis `--bloc` | | | |
| V5 Canari | /1 | | | |
| V6 a) serveur | /1 | | | |
| V6 b) navigateur | /1 | | | |
| V7 Voisin de réseau | /3 machines | | | |
| V8 Machine volée | /1 | | | |
| V9 a) expirée, b) portail coupé, c) machine en trop | /3 cas | | | |
| V10 Copie du logiciel | /2 applications | | | |
| V11 Téléchargement | /3 identités | | | |
| V12 API figée | /50 | | | |
| V12 Calme 24 h, chaque serveur primaire | /2 | | | |
| V13 Témoin redémarré | /20 | | | |
| V13 Extinction générale, puis tunnel fermé | /20 + | | | |
| V13 Extinction décalée | /5 | | | |
| V14 Charge (`C1a`, `C2a`, `C5a`, `C8a`, `C9a`) | /5 codes | | | |

Conclusion (GO, GO limité ou NO-GO, une page au plus) :
