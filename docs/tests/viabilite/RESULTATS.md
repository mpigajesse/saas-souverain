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

### Rejoué le 2026-12-04 sur la branche fusionnée `campagne/viabilite-securite` (`fd47914`)

Toute la série du pilote a été rejouée sur la branche fusionnée (2 PostgreSQL + témoin, `LAB_DECOUVRIR=true`).
Preuves : [`preuves/2026-12-04/laboratoire/`](preuves/2026-12-04/laboratoire/).

| Scénario | Passages | Verdict | Mesure | Retour | Confirmées | Perdues |
|---|---|---|---|---|---|---|
| `replique_en_retard` (V2) | 2 | PASS | jamais promue | 11,9 s | 1 193 | 0 |
| `rest_fige` (V12) | 2 | PASS | 0 bascule non demandée | 0,9 s | 1 984 | 0 |
| `coupure_primaire` (V1) | 2 | **FAIL** (seuil 5 s) | interruption 5,15 et 5,18 s | 11,8 s | 1 613 | 0 |
| `isolement_primaire` (V3) | 2 | PASS | 4,9–5,6 s (pire) | 11,9 s | 2 674 | 0 |
| `veille_primaire` (V3 veille) | 7 | **FAIL** (seuil 8 s) | 14,1 s médiane, 14,2 s pire | 9,2 s | 6 142 | 0 |
| `redemarrage_temoin` (V13) | 7 | PASS | 0,1 s | 1,0 s | 5 334 | 0 |
| `extinction_generale` (V13) | 7 | PASS | aucune écriture en cours | 15,0 s | 2 001 | 0 |
| `extinction_decalee` (V13) | 7 | PASS | aucune écriture en cours | 14,4 s | 2 001 | 0 |

Au total sur la branche fusionnée : **0 écriture perdue sur 29 227 confirmées, en 37 passages** (55 en comptant avant).

- `veille_primaire` est un **`docker pause`** de toute la machine : etcd est gelé aussi, ce qui n'est pas une vraie veille de
  portable (le disque et l'horloge continuent). L'interruption de ~14 s n'engage donc pas le banc : V3 « Veille » se jouera sur VM.
- `isolement_primaire` s'améliore (pire 5,6 s contre 7,2 s au 02-12) : la machine est disponible, la variance est moindre. PASS.
- `coupure_primaire` échoue le seuil de 5 s d'un cheveu (5,15–5,18 s), comme attendu (0,2 s de Patroni) : c'est la décision 5 du [README](README.md).

**Le pilote sait échouer.** Avec l'orchestrateur de la branche `integration-v3` (`392079f`), `replique_en_retard` rend
ÉCHEC : la réplique en retard est promue et **20 écritures acquittées sur 20 disparaissent**. Avec le code fusionné, PASS,
0 perte. Les verdicts du pilote sont eux-mêmes testés (6 tests `unittest`).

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

| Scénario | État sur le code fusionné (`fd47914`) |
|---|---|
| `veille_primaire`, `redemarrage_temoin`, `extinction_generale`, `extinction_decalee` | **mesurés** le 2026-12-04 (voir ci-dessus) ; verdicts définitifs à confirmer sur VM |
| `calme` | jamais lancé sur une longue durée (sur le banc, V12 `calme` 1 h puis 24 h) |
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

Version testée : `v3-banc-2` (branche `campagne/viabilite-securite`) · Machine : `PC 8 cœurs, 38 Go RAM, KVM ; VM sur /mnt/data` · VPS : `Debian partagé 4 vCPU / 7,6 Go (ports dédiés 10443) ` · Dates : `2026-12-04 → 06`

Installation (voir les adaptations de `INSTALLATION.md`, § notes du banc) : **réussie**. Les 3 VM
(amane-m1/.12 serveurs, amane-m3 témoin) et le VPS éditeur (pile isolée) sont installés ; le maillage
WireGuard relie les 3 machines (etcd et Patroni passent par `amane-maillage`). `campagne.py controler` :
« Inventaire correct, cluster sain, primaire : amane-m1 ».

| Test | Passages | Pire valeur | Verdict | Preuve |
|---|---|---|---|---|
| V1 Courant coupé sur le primaire | 50 | interruption 7,1 s (médiane 5,7 s ; seuil 5 s) | **FAIL** (0 perte sur 83 395) | preuves/2026-12-05/porte2/v1-coupure |
| V2 Réplique en retard | 20 | retour 35,0 s | **PASS** | preuves/2026-12-05/porte2/v2-replique-en-retard |
| V3 Isolement | 30 | 7,0 s (seuil 8 s) | **PASS** | porte2/v3-isolement |
| V3 Veille | 30 | 7,0 s (seuil 8 s) | **PASS** | porte2/v3-veille |
| V4 Perte totale | 1 | 3 VM détruites ; 35 180 contacts identiques ; 1er ajout en 21 min 39 s ; 0 donnée perdue | **PASS** (DEF-11 installeur, DEF-12 statut) | v4.md |
| V5 Canari | 1 | canari invisible chez l'éditeur (0 blobs/DB/logs) | **PASS** | v5-v8.md |
| V6 a) serveur | 1 | aucune sortie (réseau injoignable) | **PASS** | v5-v8.md |
| V6 b) navigateur | 1 | exfiltration par script possible (pas de CSP) | **échec connu** (§8, limite à écrire dans l'offre) | v5-v8.md |
| V7 Voisin de réseau | 3 machines | etcd invisible, ports fermés | **PASS** (maillage) | v5-v8.md |
| V8 Machine volée | 1 | canari lisible (disque non chiffré) | **FAIL attendu** (décision 7 : refuser l'installation) | v5-v8.md |
| V9 a) expirée | 1 | lecture seule en ~2 min, retour OK | **PASS** | v9-v11.md |
| V9 b) portail coupé | 1 | licence expirée sans effet (état Inconnu) | **échec connu** (§8) | v9-v11.md |
| V9 c) machine en trop | 1 | 3ᵉ serveur entré (etcd 3→4) | **FAIL** (doute 2 — licence non contrôlée avant etcd, maillage) | v9-v11.md |
| V10 Copie du logiciel | 1 app | copie 0,6 s, 0 secret dans l'image | mesuré (limite à écrire dans l'offre) | v9-v11.md |
| V11 Téléchargement | 3 identités | 401/401/200 | **PASS** | v9-v11.md |
| V12 API figée | 50 | 0,3 s, 0 perte | **PASS** | preuves/2026-12-05/v12-rest-fige |
| V12 Calme 1 h | 1 | 72 397 écritures, 0 perte | **PASS** | v12-calme |
| V12 Calme 24 h, chaque serveur primaire | 1/2 | **FAIL au seuil** : interruption 6,51 s à 02:15:58 UTC (médiane des 3 trous : 3,2 s ; seuil 2 s) — **0 perte sur 1 723 211**, **aucune bascule** (TL 182 stable du début à la fin). Cause : micro-gels du support hôte (qcow2 sur fuseblk NTFS 98 %), etcd m3 signale « slow disk » au même instant. | **FAIL** (banc) | preuves/2026-12-06/calme-24h |
| V13 Témoin redémarré | 20 | 0,3 s | **PASS** | v13/redemarrage-temoin |
| V13 Extinction générale | 20 | retour 100 s | **PASS** | v13/extinction-generale |
| V13 Extinction décalée | 5 | retour 135,8 s | **PASS** | v13/extinction-decalee |
| V14 a) C0a — 10 000 contacts | 1 | 10 000 acquittés, **0 absent** | **PASS** | v14.md |
| V14 b) C1a — 100 req/s, 10 min | 2 | pendant le calme : lecture p95 24,3 s, écriture p95 30 s, 12,33 % erreurs ; **au repos** : lecture p95 17,05 s, écriture p95 30 s, 7,50 % erreurs ; **0 perdu** (3 086 puis 3 771) | **NON TENU** (intégrité PASS) | v14.md |
| V14 c) C2a — 50→500 simultanés | 1 | palier 100 : lecture p95 2,2 s, écriture p95 3,8 s ; **0 perdu** (6 200) | **NON TENU** (intégrité PASS) | v14.md |
| V14 d) C5a — gros envois | 1 | 60/60 envois de 50 Mo sans coupure ; trafic léger : **0 % erreurs**, p95 72,76 ms | **PASS** | v14.md |
| V14 e) C9a — gel listmonk | 1 | 683 itérations, **75,29 % en échec**, p95 5 s ; `/health` répond encore 200 pendant le gel | **échec connu** (DEF-06) | v14.md |

**Écritures confirmées au total sur le banc (hors calme 24 h) : 0 perdue.** V1 : 83 395 · V2 : 11 425 ·
V3 : 101 273 + 100 699 · V12/V13 : ~115 000 · V14 : 19 286 (C0a 10 000 + C1a 3 086 + C2a 6 200) —
toutes confirmées, aucune perdue.

> **V14 — lecture honnête.** Les dépassements de p95 viennent de **listmonk** (pool de 25 connexions DB, gel connu
> vers ~100 demandes simultanées) sur une VM de banc à 4 Go, **pas du socle AMANE** : cluster sain, réplication
> synchrone intacte, aucun conteneur tué, **0 écriture perdue**. Caveat : C1a/C2a ont été joués **pendant le `calme`
> 24 h** (double charge sur le même PostgreSQL) → chiffres du « pire cas ». C1a est **rejoué au repos** après le
> `calme` pour séparer l'application du socle. C5a et C9a suivent (C9a en dernier, il gèle l'app).

> **V12 `calme` 24 h — lecture honnête.** Le test échoue au seuil de 2 s (**6,51 s**), mais **0 écriture perdue sur
> 1 723 211** et **aucune bascule** (Timeline 182 stable). Les deux écrivains se taisent au même instant, et etcd sur
> m3 signe au même moment un « slow disk » : les qcow2 des trois VM sont sur le **même fuseblk NTFS à 98 %**. Le défaut
> est donc **le support du banc**, pas la chaîne HA (DEF-09). Le seuil n'est pas déplacé ; V1 est à relire avec le même
> caveat. Analyse complète : `preuves/2026-12-06/calme-24h/ANALYSE.md`.

# Conclusion de la campagne de viabilité

**Banc `v3-banc-2` (branche `campagne/viabilite-securite`, PR #8) — 2026-12-04 → 2026-12-06.**
3 VM KVM (2 serveurs + 1 témoin) et un VPS éditeur ; V1 à V14 joués, `calme` 24 h, puis **perte totale**
des trois VM et reconstitution complète.

## Verdict : **GO limité — démonstration sur données fictives**

**Pas de GO pour un client pilote réel aujourd'hui.** Le socle « ne rien perdre » est solide et la reprise
après perte totale est prouvée ; quatre écarts empêchent encore une promesse commerciale ferme. Aucun n'est
une perte de données : trois sont des seuils ou des limites à écrire dans l'offre, un est un défaut réel
(V9c) à corriger avant d'activer le maillage par défaut.

## Ce qui est tenu (prouvé sur le banc)

- **Ne rien perdre : exemplaire.** **0 écriture confirmée perdue** sur ~**420 000** hors `calme`
  (V1 : 83 395 · V2 : 11 425 · V3 : 201 972 · V12/V13 : ~115 000 · V14 : 19 286) **et 0 sur 1 723 211**
  pendant le `calme` 24 h — coupures de courant réelles (VM), isolements, veilles, extinctions, réplique
  en retard, charge k6. Le pilote sait échouer (V2 : sur l'ancien code, 20/20 perdues).
- **Perte totale récupérable (V4, 2026-12-06).** Les 3 VM détruites (`virsh destroy` + qcow2 supprimés) ;
  **passphrase + deux feuilles** (ou le **bloc imprimé seul**, relais injoignable) reconstituent la DEK ;
  restauration jour 7 : **35 180 contacts, empreinte identique**, 2 listes / 1 campagne / 4 gabarits,
  contact ajouté ; **0 donnée perdue**, **21 min 39 s** de la perte au premier ajout. Banc reformé à
  3 nœuds (etcd 3 membres, réplication `sync`). Passphrase fausse, part corrompue ou en double : **refusées**.
- **V2 corrigé** ; **maillage WireGuard** : V7 PASS (etcd invisible, ports fermés), doute 1 non confirmé,
  doute 3 tenu ; **licence** expire au portail joignable ; **registre** refuse les tiers (V11) ; **canari**
  invisible (V5) ; l'application ne sort pas (V6a).
- **V12/V13** : 0 bascule non demandée (50/50), témoin redémarré 20/20, extinctions 20/20 et 5/5, 0 perte.

## Expérience Odoo 17 sur le banc (2026-12-06, avec les VM 6 Go / 4 vCPU)

Vraie application PME servie par AMANE de bout en bout — preuve complète : `docs/tests/viabilite/preuves/2026-12-06/odoo.md`.

- **Déploiement** : application `Odoo 17.0` validée au portail (`editeurs/odoo@sha256:94afce…`), rattachée à la
  licence active ; manifeste (commande, `pre_start` pour `-i base`, santé `/web/health`) ; compose généré par
  l'orchestrateur ; image pré-tirée ; `/web/health` → `{"status":"pass"}` en ~40 s sur m1 et ~50 s sur m2.
- **Métier** : XML-RPC à travers AMANE — module Vente installé, partenaire, produit, **commande S00001 confirmée
  (2 760 €)** ; m1 et m2 (multi-appareils) servent les mêmes données.
- **Bascule réelle** : `virsh destroy amane-m1` → m2 primaire en **3 s**, `S00034` saisie après coupure, **0 perte** ;
  m1 revient réplique (`recovery=t`), cluster sain « primaire : amane-m2 ».
- **Sauvegarde/restauration jour 7** : `sauvegarde-application-7` (3,59 Mo chiffrés) ; commande créée après la
  sauvegarde **disparaît** de la restauration, droits (`res_groups_users_rel`) présents dans la sauvegarde sont
  **rendus** — restauration fidèle, indépendante du schéma applicatif.
- **Limites actées** : pas de volume (filestore Odoo en couche conteneur, non sauvegardé) ; la propriété des
  volumes applicatifs n'est pas pilotée par AMANE ; Odoo réinitialise les groupes de l'utilisateur de base à son
  redémarrage (comportement applicatif, pas du socle).

## Ce qui bloque le GO strict

1. **V1 — seuil 5 s non tenu** : médiane 5,7 s, pire 7,1 s (9/50), **0 perte**. Sur VM, ~2 s viennent de
   Patroni. → **Décision 5** : relever la cible (6 s) ou optimiser avant promesse. Caveat : les micro-gels
   du support `fuseblk` (DEF-09) peuvent gonfler la queue, comme pour le `calme`.
2. **V9c / doute 2 (défaut réel)** : la licence n'est pas contrôlée avant l'entrée dans etcd quand le maillage
   est actif — un 3ᵉ serveur entre (etcd 3→4) malgré 2 postes. → corriger en **branche dédiée** avant de
   recommander le maillage par défaut (décision 1).
3. **V8 — disque non chiffré** : données lisibles au repos (décision 7 : refuser l'installation pour un vrai client).
4. **V12 `calme` 24 h hors seuil (2 s)** : 6,51 s, mais **0 perte sur 1 723 211** et **aucune bascule** ;
   cause = support du banc (qcow2 sur `fuseblk` NTFS 98 %, « slow disk » etcd simultané, DEF-09). Seuil non déplacé.
5. **V14 — latences non tenues, intégrité parfaite** : goulot **listmonk** (pool 25 connexions, gel vers
   ~100 simultanés) sur VM 4 Go, **pas le socle** ; C5a PASS (60/60 × 50 Mo), 0 perdu. À dimensionner dans l'offre.

## Limites à écrire dans l'offre

V6b (exfiltration navigateur possible, pas de CSP) · V9b (portail bloqué → licence sans effet) ·
V10 (copie du logiciel en 0,6 s, aucun secret dans l'image) · V14 (plafond applicatif listmonk).

## Après la campagne (hors périmètre produit, à traiter)

- **DEF-11** : après une perte totale, l'installeur ne propose pas `-nouveau-cluster` ; contournement manuel
  documenté dans `DEFAUTS.md`. À corriger dans l'installeur.
- **DEF-12** : `ss-node status` dit « récupération non configurée » alors que la console et la base disent
  configurée (affichage seul).
- Décisions 1, 2, 5, 6 et 7 du README à ratifier ; V9c corrigé en branche dédiée ; V1/V14 rejoués hors du
  support `fuseblk` et avec des VM dimensionnées (6–8 Go / 4 vCPU) avant toute promesse commerciale.

## Recommandation

**GO limité** : la campagne peut être présentée en **démonstration sur données fictives** (le « ne rien
perdre » et la reprise après perte totale sont prouvés). **NO-GO pour un client pilote réel** tant que la
décision 5 (V1) n'est pas tranchée, V9c corrigé, et V8 (chiffrement) traité. La décision finale revient à
l'équipe (PR #8, non fusionnée). Message prêt à envoyer : [`MESSAGE-GROUPE.md`](MESSAGE-GROUPE.md).
