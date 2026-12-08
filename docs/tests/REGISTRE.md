# Registre des résultats de tests — AMANE

Ce fichier est **la** source unique des résultats. Chaque tâche du pilote doit
y ajouter sa ligne avant de rendre la main. Un test qui n'est pas ici n'est pas
compté, même s'il a été exécuté.

Il est volontairement plat et analysable : `tools/registre.py` le relit et
produit la synthèse de couverture. Ne pas transformer ce tableau en prose.

## Convention

- **Code** : identifiant du plan de référence (`C-01`, `N-03`, `L-04`, `D-01`,
  `HA-02`, `R-01`, `E2E-01`) ou `A-xx` pour une épreuve de campagne.
- **Résultat** : `PASS`, `FAIL`, `BLOQUE`, `NON TENU`, `SKIP`.
  - `PASS` : l'assertion du plan est vérifiée par une preuve.
  - `FAIL` : l'assertion est vérifiée et elle est fausse.
  - `BLOQUE` : non exécutable en l'état (dépendance absente, environnement).
  - `NON TENU` : exécuté, cible de performance ou de charge non atteinte.
  - `SKIP` : non pertinent sur ce banc, avec la raison.
- **Preuve** : chemin vers la sortie brute ou le rapport, jamais « cf. message ».
- Toute ligne doit être **reproductible** : la commande exacte figure dans le
  rapport cité, pas dans ce registre.

## Synthèse de couverture

| Groupe | Plan | Prévus | Passés | Échecs | Bloqués | Non tenus | Ignorés |
|---|---|---:|---:|---:|---:|---:|---:|
| C — socle cryptographique | C | 6 | 6 | 0 | 0 | 0 | 0 |
| N — nœud PME | N | 6 | 6 | 0 | 0 | 0 | 0 |
| R — relais zero-knowledge | R | 3 | 3 | 0 | 0 | 0 | 0 |
| D — portail éditeur | D | 6 | 6 | 0 | 0 | 0 | 0 |
| HA — haute disponibilité | HA | 6 | 6 | 0 | 0 | 0 | 0 |
| E — chaos | E | 5 | 4 | 0 | 1 | 0 | 0 |
| M — acceptation E2E | M | 3 | 3 | 0 | 0 | 0 | 0 |
| L — charge | L | 12 | 9 | 0 | 0 | 2 | 0 |
| A — campagne | A | 14 | 13 | 0 | 0 | 1 | 0 |
| V — viabilité (banc) | V | 26 | 17 | 7 | 0 | 2 | 0 |

## Registre

| Code | Intitulé | Groupe | Résultat | Preuve | Date | Tâche |
|---|---|---|---|---|---|---|
| C-01 | Corruption part Shamir interceptée par AEAD | C | PASS | docs/tests/artifacts-c01/ | 2026-11-25 | C-01 |
| C-02 | Vecteurs RFC 7748 de petit ordre et point à l'infini (seal_dek / open_sealed_dek) | C | PASS | docs/tests/artifacts-securite/c02-apres.txt | 2026-12-01 | SEC-3.1 |
| C-03 | Troncatures du sealed box (0/31/32/79 octets) et altération de la clé éphémère | C | PASS | docs/tests/artifacts-c01/ | 2026-11-25 | C-01 |
| C-04 | Zéroïsation mémoire (ZeroizeOnDrop) inspectée en unsafe après drop | C | PASS | docs/tests/artifacts-c01/ | 2026-11-25 | C-01 |
| C-05 | Torn write (len=256) et en-tête DoS (len=0xFFFFFFFF) dans ss-journal | C | PASS | docs/tests/artifacts-securite/c05-c06-apres.txt | 2026-12-01 | SEC-3.2 |
| C-06 | Régression d'époque (epoch=4 après epoch=5, JournalError::EpochRegression) | C | PASS | docs/tests/artifacts-securite/c05-c06-apres.txt | 2026-12-01 | SEC-3.3 |
| N-01 | Split-brain dans la garde de quorum (deux Role=Leader) | N | PASS | docs/tests/artifacts-n01/n01-split-brain-cargo-test.txt | 2026-12-01 | N-01 |
| N-02 | Fencing continu par timeline PostgreSQL (locale 2, cluster 3) | N | PASS | docs/tests/artifacts-n01/harness-n01-n05.log | 2026-11-25 | N-01 |
| N-03 | DoS codes d'enrôlement (5 requêtes invalides, rate-limit, temps constant) | N | PASS | docs/tests/artifacts-securite/n03-n04-retest.txt | 2026-12-01 | SEC-5.1 |
| N-04 | Streaming mémoire backup pg_dump 5 Go (RSS<128 Mo, AEAD par morceau) | N | PASS | docs/tests/artifacts-securite/n03-n04-retest.txt | 2026-12-01 | SEC-5.1 |
| N-05 | Atomicité restore (blob altéré 1 bit, échec avant pg_restore) | N | PASS | docs/tests/artifacts-n01/harness-n01-n05.log | 2026-11-25 | N-01 |
| N-06 | Étanchéité reverse proxy (hop-by-hop, normalisation, isolation, 502) | N | PASS | docs/tests/artifacts-n01/harness-n06.log | 2026-11-25 | N-01 |
| R-01 | Isolation multi-tenant : jeton A sur blob de B (GET/PUT/DELETE), HMAC du tenant_id ; 401 attendu (plan amendé le 2026-12-01, décision R-01) | R | PASS | docs/tests/artifacts-r01/r01-sortie.txt | 2026-12-01 | SEC-arbitrage |
| R-02 | Coupure TCP à 20 % d'un blob de 500 Mo : aucun résidu, GET=404, ré-émission | R | PASS | docs/tests/artifacts-r01/r02-preuves-complementaires.md | 2026-11-25 | R-01 |
| R-03 | Liaison cryptographique : blob amane copié en application refusé (AAD tenant/base/date) | R | PASS | docs/tests/artifacts-r01/r03-sortie.txt | 2026-11-25 | R-01 |
| D-01 | Jeton valide du tenant B + installation_id du tenant A (usurpation) | D | PASS | docs/tests/artifacts-securite/d01-apres.txt | 2026-12-01 | SEC-1.1 |
| D-02 | Enregistrement sur licence expirée (403 license_expired, is_active=False prioritaire) | D | PASS | docs/tests/artifacts-securite/d02-apres.txt | 2026-12-01 | SEC-1.2 |
| D-03 | Deux POST register concurrents, licence à 1 siège (1×201, 1×403, actif=1) | D | PASS | docs/tests/artifacts-securite/d03-apres.txt | 2026-12-01 | SEC-1.3 |
| D-04 | Confinement du compose généré (réseau internal, app sans port, PG/etcd ailleurs) | D | PASS | docs/tests/artifacts-d01/ | 2026-11-25 | D-01 |
| D-05 | Manifeste dangereux (docker.sock, /etc, /proc, file://, gopher://) ; sh -c accepté (décision D-05c) | D | PASS | docs/tests/artifacts-securite/d05-apres.txt | 2026-12-01 | SEC-1.6 |
| D-06 | Registre 401/403/500 (infrastructure, pas 409) et SSRF 302 vers 169.254.169.254 | D | PASS | docs/tests/artifacts-securite/d06-apres.txt | 2026-12-01 | SEC-1.5 |
| HA-01 | Élection de lease etcd : un seul leader, followers, aucune double promotion | HA | PASS | docs/tests/artifacts-ha01/ha01-election.log | 2026-11-25 | HA-01 |
| HA-02 | Mutex « force-right » : un opérateur ne peut pas forcer deux bascules | HA | PASS | docs/tests/artifacts-ha01/ha02-06-harness.log | 2026-11-25 | HA-01 |
| HA-03 | Keepalive gRPC : session survit à une coupure courte, reprise sans double enrôlement | HA | PASS | docs/tests/artifacts-ha01/ha02-06-harness.log | 2026-11-25 | HA-01 |
| HA-04 | Bascule HAProxy : backend suit le leader en < 5 s, aucun routage non-leader | HA | PASS | docs/tests/artifacts-ha01/ha04-bascule.log | 2026-11-25 | HA-01 |
| HA-05 | Hystérésis de synchronisation : pas d'oscillation du mode synchrone au seuil | HA | PASS | docs/tests/artifacts-ha01/ha02-06-harness.log | 2026-11-25 | HA-01 |
| HA-06 | Bootstrap concurrent : deux nœuds démarrés ensemble → un seul cluster | HA | PASS | docs/tests/artifacts-ha01/ha02-06-harness.log | 2026-11-25 | HA-01 |

<!-- Les lignes sont ajoutées par les tâches, une par test, dans l'ordre de code. -->

| M-01 | E2E-01 : Créateur → mon-espace → installer serveur → attente premier démarrage | M | PASS | docs/tests/M-E2E.md | 2026-11-26 | M-01 |
| M-02 | E2E-02 : Login → Applications → brouillon JSON → Valider → édition désactivée → rattachement licence | M | PASS | docs/tests/M-E2E.md | 2026-11-26 | M-01 |
| M-03 | E2E-03 : /mon-espace 1 serveur → 2ᵉ apparaît → bannière témoin → installeur → enregistré → bannière disparaît | M | PASS | docs/tests/M-E2E.md | 2026-11-26 | M-01 |

| A-00 | Banc de trois machines virtuelles réelles (KVM, sans root) | A | PASS | docs/tests/BANC-VM.md | 2026-11-25 | A-00 |
| A-01 | Baseline des tests existants (Go, Rust, Django) | A | PASS | docs/tests/BASELINE.md | 2026-11-25 | A-01 |
| A-02 | Charge API Portail L-01 avec k6 | A | NON TENU | docs/tests/L01.md | 2026-11-25 | A-02 |
| A-03 | Inventaire réel du banc et de la pile | A | PASS | docs/tests/INVENTAIRE.md | 2026-11-25 | A-03 |
| A-04 | AMANE à vide, mesures 10 minutes | A | PASS | docs/tests/A-VIDE.md | 2026-11-25 | A-04 |
| A-05 | Audit sécurité de la pile en service | A | PASS | docs/tests/SECURITE.md | 2026-11-25 | A-05 |
| A-06 | Trois SaaS avec processus métier réel | A | PASS | docs/tests/APPS.md | 2026-11-25 | A-06 |
| A-07 | Réplication PostgreSQL et réplicabilité | A | PASS | docs/tests/REPLICATION.md | 2026-11-25 | A-07 |
| A-08 | Extinction de machine, quorum et bascule | A | PASS | docs/tests/QUORUM.md | 2026-11-25 | A-08 |
| A-09 | Souveraineté, protection du logiciel, installation | A | PASS | docs/tests/SOUVERAINETE.md | 2026-11-25 | A-09 |
| A-10 | Maillage WireGuard (F2b) : ports du cluster fermés, bascule par perte de machine sans ligne perdue | A | PASS | docs/tests/artifacts-securite/f2b-maillage.txt | 2026-12-02 | F2b |
| A-11 | Restauration : lecture, écriture et migration par le compte de l'application (REST-01) | A | PASS | docs/tests/artifacts-securite/rest-01.txt | 2026-12-02 | REST-01 |
| A-12 | Pile sans root ni capacité (F4b, F3b, F1b) : mise à jour sur place, données intactes, bascule | A | PASS | docs/tests/artifacts-securite/f4b-moindre-privilege.txt | 2026-12-02 | F4b |
| A-13 | HTTPS seul (S3c) : redirections, cookies, registre, relais et connexion par le vrai proxy | A | PASS | docs/tests/artifacts-securite/s3c-https-seul.txt | 2026-12-02 | S3c |
| A-14 | HTTPS du nœud (S3d, étape 1) : autorité de la PME, console chiffrée, sessions séparées, enrôlement | A | PASS | docs/tests/artifacts-securite/s3d-https-noeud.txt | 2026-12-03 | S3d |
| A-15 | Console isolée de l'application (APP-01), import de l'autorité, « HTTPS seul », enrôlement par empreinte (S3d, étape 2), dans Chromium | A | PASS | docs/tests/artifacts-securite/s3d-navigateur.txt | 2026-12-03 | S3d, APP-01 |
| A-16 | Liens du portail selon le HTTPS de chaque serveur (S3d, étape 3) : deux nœuds, un arrêté, dans Chromium | A | PASS | docs/tests/artifacts-securite/s3d-portail.txt | 2026-12-03 | S3d |
| A-17 | Pile sans root et maillage WireGuard ensemble, trois machines simulées : privilèges, trafic, enrôlement, HTTPS seul, pertes de machines, sauvegarde | A | PASS | docs/tests/artifacts-securite/c-sans-root-maillage.txt | 2026-12-03 | F2b, F4b |
| L-02 | Charge relais zero-knowledge (débit, latence) | L | PASS | docs/tests/L-02-12.md | 2026-11-26 | L-02 |
| L-03 | Charge nœud Rust (ss-node) | L | PASS | docs/tests/L-02-12.md | 2026-11-26 | L-02 |
| L-04 | Réplication synchrone sous charge | L | PASS | docs/tests/L-02-12.md | 2026-11-26 | L-02 |
| L-05 | Bascule sous charge (failover, non-perte) | L | PASS | docs/tests/L-02-12.md | 2026-11-26 | L-02 |
| L-06 | Sauvegarde chiffrée gros volume | L | PASS | docs/tests/L-02-12.md | 2026-11-26 | L-02 |
| L-07 | Restauration gros volume | L | PASS | docs/tests/L-02-12.md | 2026-11-26 | L-02 |
| L-08 | Isolation charge multi-tenant relais | L | PASS | docs/tests/L-02-12.md | 2026-11-26 | L-02 |
| L-09 | Portail multi-tenant (isolation non vérifiable) | L | NON TENU | docs/tests/L-02-12.md | 2026-11-26 | L-02 |
| L-10 | Latence réseau inter-machines sous charge | L | PASS | docs/tests/L-02-12.md | 2026-11-26 | L-02 |
| L-11 | HAProxy sous charge | L | PASS | docs/tests/L-02-12.md | 2026-11-26 | L-02 |
| L-12 | Performance disque chiffré (chiffrement absent) | L | NON TENU | docs/tests/L-02-12.md | 2026-11-26 | L-02 |
| E-01 | Partition asymétrique avec keepalive 1 s | E | PASS | docs/tests/artifacts-e01/e-chaos.log | 2026-11-26 | E-01 |
| E-02 | Double kill du primaire simultané | E | PASS | docs/tests/artifacts-e01/e-chaos.log | 2026-11-26 | E-01 |
| E-03 | Coupure REST du primaire vivant, port 8008 (< 6 s) : bascule 5,5 s à loop_wait 1 s, zéro perte, pas de second écrivain | E | PASS | docs/tests/artifacts-e03/ | 2026-12-01 | E-03 |
| E-04 | Arrêt du registry pendant la validation | E | BLOQUE | docs/tests/artifacts-e01/e-chaos.log | 2026-11-26 | E-01 |
| E-05 | Perte du superviseur du primaire : aucune bascule (ancien scénario E-03) | E | PASS | docs/tests/artifacts-e03/e05.txt | 2026-12-01 | E-03 |

## Campagnes

| Campagne | Périmètre | Tâches | P0 couverts | Date | Synthèse |
|---|---|---|---|---:|---|
| 1 | État du système, sécurité, SaaS, souveraineté, charge, réplication, chaos | 10 | 0 / 6 | 2026-11-25 | `docs/tests/` |
| 2 | Tests fonctionnels P0 du plan exhaustif (C, N, R, D, HA) | 0 | 0 / 6 | à venir | — |
| 3 | Viabilité sur banc 3 VM + VPS éditeur : V1–V14 (perte, secret, licence, charge, reprise) | 14 tests | — | 2026-12-04 → 06 | `docs/tests/viabilite/RESULTATS.md` |

### Campagne 3 — viabilité, banc `v3-banc-2` (2026-12-04 → 06)

Une ligne par test du plan V1–V14. Détail, chiffres et liens : `docs/tests/viabilite/RESULTATS.md` ;
défauts : `docs/tests/viabilite/DEFAUTS.md`. Les preuves V1–V3, V12, V13 sont sous
`docs/tests/viabilite/preuves/2026-12-05/` ; V5–V11 et V14 sont des rapports `.md` du même dossier.

| Code | Intitulé | Groupe | Résultat | Preuve | Date | Tâche |
|---|---|---|---|---|---|---|
| V1 | Courant coupé sur le primaire (×50) | V | FAIL | docs/tests/viabilite/preuves/2026-12-05/porte2/v1-coupure | 2026-12-05 | campagne |
| V2 | Réplique en retard (×20) | V | PASS | docs/tests/viabilite/preuves/2026-12-05/porte2/v2-replique-en-retard | 2026-12-05 | campagne |
| V3a | Isolement du primaire (×30) | V | PASS | docs/tests/viabilite/preuves/2026-12-05/porte2/v3-isolement | 2026-12-05 | campagne |
| V3b | Veille du primaire (×30) | V | PASS | docs/tests/viabilite/preuves/2026-12-05/porte2/v3-veille | 2026-12-05 | campagne |
| V4 | Perte totale des deux serveurs | V | PASS | docs/tests/viabilite/preuves/2026-12-06/v4.md (35 180 contacts identiques, contact ajouté en 21 min 39 s, mauvaises passphrase/part refusées ; DEF-11/12) | 2026-12-06 | campagne |
| V5 | Canari invisible chez l'éditeur | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v5-v8.md | 2026-12-05 | campagne |
| V6a | Application malveillante, côté serveur | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v5-v8.md | 2026-12-05 | campagne |
| V6b | Application malveillante, par le navigateur | V | FAIL | docs/tests/viabilite/preuves/2026-12-05/v5-v8.md (limite : pas de CSP) | 2026-12-05 | campagne |
| V7 | Voisin de réseau (etcd, ports) | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v5-v8.md | 2026-12-05 | campagne |
| V8 | Machine volée (disque non chiffré) | V | FAIL | docs/tests/viabilite/preuves/2026-12-05/v5-v8.md (décision 7) | 2026-12-05 | campagne |
| V9a | Licence expirée, portail joignable | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v9-v11.md | 2026-12-05 | campagne |
| V9b | Licence expirée, portail coupé | V | FAIL | docs/tests/viabilite/preuves/2026-12-05/v9-v11.md (état Inconnu, aucun effet) | 2026-12-05 | campagne |
| V9c | Machine en trop (licence 2 postes) | V | FAIL | docs/tests/viabilite/preuves/2026-12-05/v9-v11.md (doute 2, etcd 3→4) | 2026-12-05 | campagne |
| V10 | Copie du logiciel | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v9-v11.md (0,6 s, 0 secret ; limite d'offre) | 2026-12-05 | campagne |
| V11 | Téléchargement sans être client | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v9-v11.md (401/401/200) | 2026-12-05 | campagne |
| V12a | API Patroni figée 1,5 s (×50) | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v12-rest-fige | 2026-12-05 | campagne |
| V12b | Calme 1 h | V | PASS | docs/tests/viabilite/preuves/2026-12-05/20261205-000007 | 2026-12-05 | campagne |
| V12c | Calme 24 h, primaire m1 | V | FAIL | preuves/2026-12-06/calme-24h (6,51 s > 2 s ; 0 perte sur 1 723 211 ; TL 182 ; cause = support hôte, DEF-09) | 2026-12-06 | campagne |
| V13a | Témoin redémarré (×20) | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v13/redemarrage-temoin | 2026-12-05 | campagne |
| V13b | Extinction générale (×20) | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v13/extinction-generale | 2026-12-05 | campagne |
| V13c | Extinction décalée (×5) | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v13/extinction-decalee | 2026-12-05 | campagne |
| V14a | C0a — 10 000 contacts | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v14.md | 2026-12-05 | campagne |
| V14b | C1a — 100 req/s, 10 min | V | NON TENU | docs/tests/viabilite/preuves/2026-12-05/v14.md (intégrité PASS ; au repos : 7,50 % erreurs, p95 17,05 s/30 s) | 2026-12-06 | campagne |
| V14c | C2a — 50→500 simultanés | V | NON TENU | docs/tests/viabilite/preuves/2026-12-05/v14.md (intégrité PASS, p95 non tenus) | 2026-12-05 | campagne |
| V14d | C5a — gros envois | V | PASS | docs/tests/viabilite/preuves/2026-12-05/v14.md (60/60, 0 % erreurs, p95 72,76 ms) | 2026-12-06 | campagne |
| V14e | C9a — gel listmonk | V | FAIL | docs/tests/viabilite/preuves/2026-12-05/v14.md (75,29 % échecs, app gelée non signalée — DEF-06) | 2026-12-06 | campagne |

## Ce que ce registre ne dit pas encore

Les groupes C, N, R, D, HA, E, M et L ont été renseignés depuis la campagne 1
(campagnes SEC, HA, E, L) : leurs lignes figurent ci-dessus. La campagne 3 ajoute
le groupe **V** (viabilité sur banc réel). Ce qui reste ouvert n'est pas une case
vide mais un **défaut** ou une **limite** documentés dans
`docs/tests/viabilite/DEFAUTS.md` : V1 (seuil de 5 s), V6b (CSP), V8 (disque non
chiffré), V9b (portail coupé), V9c (licence/maillage), V14 (charge applicative).

## Historique des campagnes

| Campagne | Périmètre | Tâches | Date | Rapport de synthèse |
|---|---|---|---|---|
| Expérience Odoo 17 | Vraie appli PME (Odoo 17 CE) déployée par AMANE : manifeste, registre, compose, métier, multi-appareils, bascule, sauvegarde/restauration jour 7 | 5 | 2026-12-06 | `docs/tests/viabilite/preuves/2026-12-06/odoo.md` · `RESULTATS.md` § Expérience Odoo |