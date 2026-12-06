# V12c — `calme` 24 h (m1 primaire) : FAIL au seuil, 0 perte

Essai lancé le **2026-12-05 14:42:46 UTC**, terminé le **2026-12-06 14:42:46 UTC**
(`resultats/banc/v12-calme-24h/20261205-144246`, version `v3-banc-2`).
Sonde : deux écrivains (m1 et m2) à ~10 insertions/s chacun, plus les deux sessions
longues ; le pilote juge l'écart maximal entre deux écritures **confirmées** et perd
l'essai au-delà de **2,0 s** (`SEUILS["calme"]`).

## Verdict

| Mesure | Valeur | Seuil | Verdict |
|---|---|---|---|
| Interruption maximale | **6,51 s** (02:15:58 → 02:16:04 UTC) | 2,0 s | **FAIL** |
| Écritures confirmées | **1 723 211** | — | — |
| Écritures perdues | **0** | 0 | **PASS** |
| Bascule non demandée | **aucune** (Timeline 182 du début à la fin) | 0 | **PASS** |
| Écrivains muets en fin d'essai | **aucun** (`muets: []`) | 0 | **PASS** |

Le seuil **n'a pas été déplacé** : le test est FAIL, et le restera dans le tableau.

## Les trois interruptions

Les deux écrivains (m1 et m2) s'arrêtent **au même instant**, à la milliseconde près :

| # | m1 | m2 | Durée |
|---|---|---|---|
| 1 | 02:15:58.265 → 02:16:04.763 | 02:15:58.248 → 02:16:04.759 | **6,50 / 6,51 s** |
| 2 | 10:19:35.245 → 10:19:38.467 | 10:19:35.347 → 10:19:38.475 | 3,22 / 3,13 s |
| 3 | 13:12:54.914 → 13:12:56.135 | 13:12:54.913 → 13:12:56.130 | 1,22 / 1,22 s |

Détail des pannes côté client (timeouts de 2 s, reconnexion en 0,6 s) : 3 timeouts
consécutifs à 02:16 (4,4 s), 1 à 10:19 (1,15 s). Le serveur, lui, a bien exécuté les
insertions lentes : `duration: 2881,7 ms` et `2815,1 ms` à 10:19:38, `1125,7 ms` et
`1128,2 ms` à 13:12:56. À 02:16 la connexion a été fermée par le client avant la
réponse (pas de durée côté serveur).

## Cause : le stockage du banc, pas le produit

Faisceau d'indices, tous concordants :

1. **Les deux écrivains s'arrêtent exactement ensemble.** Ils écrivent chacun leur
   journal en `fsync` sur le disque de leur VM ; les deux images qcow2 sont sur le
   **même support hôte**, `/mnt/data`, un **fuseblk NTFS à 98 %** (28 Go libres sur
   954), monté en `cache=none` côté qemu. Un gel du support hôte fige les deux VM
   au même instant, même si le primaire et le secondaire sont sains.
2. **etcd le dit lui-même.** Sur m3 (témoin, indépendant de PostgreSQL), au même
   instant que le trou n° 3 :
   `13:12:56.114Z … "leader failed to send out heartbeat on time; took too long,
   leader is overloaded likely from slow disk" … exceeded-duration 764 ms`.
   Un composant qui ne parle pas à PostgreSQL signale un disque lent au moment exact
   où la sonde se tait.
3. **Le serveur a réellement attendu** (insertions de 2,8 s et 1,1 s mesurées côté
   PostgreSQL), ce qui exclut un simple retard du client.
4. **Aucune bascule, aucune perte, aucun écrivain muet.** Le défaut n'est pas dans la
   chaîne de haute disponibilité : il est dans le temps de réponse du support.

Le déclencheur exact (métadonnée NTFS, écriture concurrente du support, `fsync` du
FUSE) n'est pas identifiable après coup. Ce qui est établi : **le support hôte est
commun aux trois VM, il est saturé et lent, et le seul composant qui le dit
explicitement est etcd**. Le produit, lui, n'a ni perdu d'écriture ni basculé.

## Conséquences pour la campagne

- **V12c = FAIL** (seuil tenu), avec la cause « banc » documentée : `DEFAUTS.md`
  DEF-09. Ne pas conclure « le cluster ne tient pas 24 h » : sur ce banc, c'est le
  disque hôte qui ne tient pas 24 h sans micro-gel.
- **V1 (coupure du primaire) est à relire avec ce caveat** : la médiane de 5,7 s
  peut inclure des gels du même support. Le chiffre reste publié tel quel ; une
  re-mesure sur disque local est nécessaire pour trancher la décision 5.
- **V14 (C1a/C2a)** a été joué pendant ce calme : le goulot applicatif (pool
  listmonk) reste la cause principale des p95, mais le support explique une partie
  de la variance. C1a est rejoué au repos juste après.
- Le banc n'a pas besoin d'être « réparé » pour finir la campagne : les VM sont
  saines, le cluster est sain, et le défaut est connu. Pour une re-mesure propre, il
  faudra des images qcow2 sur un système de fichiers local (ext4/XFS), pas un NTFS
  FUSE à 98 %.

## Défaut annexe observé (sans lien avec les trous)

Sur m1, le worker `bg_mon` (dans `shared_preload_libraries`) **échoue toutes les
secondes** à se lier à `:::8080`, puis redémarre : ~130 000 lignes de log depuis le
2026-12-04 22:17. Bruit et travail inutile, pas d'effet sur les données.
Fiche : `DEFAUTS.md` DEF-10.
