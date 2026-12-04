# Campagne de viabilité : une machine et un VPS

## Ta mission

Dire, preuves à l'appui, si AMANE peut être confié à une première PME, et où sont ses limites.

Tu as ce que les bancs précédents n'avaient pas : un contrôle total sur toutes les machines. Un script peut donc couper le
courant du primaire 50 fois dans une nuit et recompter chaque écriture confirmée. À la main, sur de vrais PC, on le fait 6 fois.

| Fichier | Contenu |
|---|---|
| [`BILAN-ET-FUSION.md`](BILAN-ET-FUSION.md) | **À lire en premier** : réunir les deux branches, puis ton travail dans l'ordre |
| [`INSTALLATION.md`](INSTALLATION.md) | Monter le banc : 3 VM (la PME) sur ta machine, l'éditeur sur le VPS |
| [`PROCEDURES.md`](PROCEDURES.md) | Les 14 tests V1 à V14 : commandes, KPI, seuils |
| [`RESULTATS.md`](RESULTATS.md) | Ce qui est déjà mesuré, et le tableau à remplir |
| `tools/campagne/campagne.py` | Le pilote : il casse, attend, recompte, juge |

## Deux machines, est-ce assez ?

Oui, parce que ta machine en porte trois. Une bascule exige trois votants (deux serveurs et un témoin) : avec un serveur sur ta
machine et l'autre sur le VPS, la perte de celui qui porte aussi le témoin arrête tout. Le VPS joue donc l'éditeur, à distance,
comme dans la réalité.

Ce que ce banc **ne peut pas** prouver, et qui restera à faire sur de vrais PC : une coupure d'alimentation avec un vrai disque,
la mise en veille d'un portable, Windows et Docker Desktop, 24 h sur un vrai réseau. Ne l'écris donc jamais dans un résultat.

## L'ordre, avec ses portes

| Étape | Faire | Passer à la suite si |
|---|---|---|
| 1. Laboratoire, 1 h 30 | `chaos.sh` et le pilote sur `ha-lab` (ci-dessous) | mêmes verdicts que `RESULTATS.md`, et les quatre scénarios qui y manquent sont mesurés |
| 2. Banc, 1 à 2 jours | `INSTALLATION.md`, corrigé au passage | `controler` répond « cluster sain » |
| 3. Sans informaticien | V12 (d'abord `calme` 1 h), puis V13 | aucune bascule non demandée, aucune réparation |
| 4. Ne rien perdre | V2, V1, V3 ; une nuit chacun | 0 écriture confirmée perdue |
| 5. Ne rien laisser voir | V5 à V8 | tous les verdicts écrits, échecs compris |
| 6. Protéger l'éditeur | V9 à V11 | pareil |
| 7. Charge | V14 | pareil |
| 8. Perte totale | V4, en dernier | pareil |

L'étape 3 passe avant l'étape 4 : un cluster qui bascule tout seul fausse toutes les autres mesures.
À la première écriture perdue, le pilote s'arrête et laisse le cluster en l'état. **Ne répare rien** : copie les journaux, puis préviens l'équipe.

### Étape 1, en détail

```bash
git clone https://github.com/mpigajesse/saas-souverain.git && cd saas-souverain && git checkout campagne/viabilite-securite   # ta branche de fusion
docker build -t amane-orchestrator:lab orchestrator-go
LAB_DECOUVRIR=true bash ha-lab/chaos.sh temoin replique_en_retard     # laisse le laboratoire allumé
I=tools/campagne/inventaire.ha-lab.json
python3 tools/campagne/campagne.py -i $I controler
python3 tools/campagne/campagne.py -i $I lancer tout --passages 2 --attente 25 --observation 90
cd ha-lab && docker compose down -v
```

Prérequis : Docker, Python 3.10 et bash. Les conteneurs `*-m1`, `*-m2` et `*-m3` sont détruits et recréés.

**Vérifie aussi que le pilote sait échouer.** Reconstruis l'orchestrateur d'avant la correction
(`git archive 392079f orchestrator-go | tar -x -C /tmp && docker build -t amane-orchestrator:lab /tmp/orchestrator-go`),
relance `chaos.sh` puis `replique_en_retard` : le verdict doit être FAIL. Un test qui ne peut pas échouer ne prouve rien.

Les verdicts eux-mêmes sont testés : `python3 -m unittest discover -s tools/campagne`. À relancer après toute modification du pilote.

**Méfie-toi d'un résultat trop beau.** Le 2026-12-04, cinq isolements du primaire ont été jugés PASS avec 0,1 s d'interruption :
le programme d'écriture s'était bloqué, et son silence passait pour un succès. Un isolement dure plusieurs secondes ; si un chiffre
te surprend, ouvre `m1.jsonl` et `m2.jsonl` du passage avant de le recopier.

## Règles

1. **Une version figée** par campagne. Note le commit (`--version $(git rev-parse --short HEAD)`). Un correctif refait les tests qu'il touche.
2. **Les seuils se décident avant**, avec l'équipe. On ne les déplace pas après avoir vu le résultat.
3. **Aucun secret** dans le dépôt, les captures ou une conversation avec une IA : `.env`, jetons, passphrase, feuilles de récupération,
   valeurs sous `/amane/secrets/`. Le dépôt est **public**.
4. Les manipulations de clés (récupération, parts papier) sont faites par un humain.
5. Aucune donnée réelle : contacts en `.invalid` seulement.
6. Travaille sur ta propre branche, `campagne/viabilite-securite` (voir `BILAN-ET-FUSION.md`). Pas de fusion sans accord de l'équipe.
7. Ne corrige pas un défaut au milieu d'une série : note-le, finis la série, corrige dans une branche, refais.

## Ce que tu rends

1. `INSTALLATION.md` corrigé par ce que tu as vraiment tapé.
2. `RESULTATS.md` rempli, avec pour chaque test : version, passages, pire valeur, verdict, lien vers la preuve.
3. Pour chaque campagne du pilote : `BILAN.md`, `campagne.json` et `essais.jsonl` dans `docs/tests/viabilite/preuves/<date>/`.
   Les relevés complets et les journaux restent chez toi, sauf ceux d'un échec, relus avant publication.
4. Une fiche par défaut : étapes exactes, fréquence (« 3 fois sur 50 »), journal, gravité.
5. Une conclusion d'une page : GO, GO limité ou NO-GO, et une ligne par test dans `docs/tests/REGISTRE.md`.

| Décision | Condition |
|---|---|
| **GO** (client pilote) | V1 à V5, V7, V8, V12, V13 en PASS ; V6, V9, V11 en PASS ou limite écrite dans l'offre ; confirmation courte sur vrais PC |
| **GO limité** (démonstration, données fictives) | V1 à V3, V12 et V13 en PASS |
| **NO-GO** | un échec à V1, V2, V3 ou V4 |

## Décisions à demander avant l'étape 3

| # | Question | Proposition |
|---|---|---|
| 1 | Promesse faite aux éditeurs de SaaS | « Pas d'usage sans licence, pas de téléchargement par un tiers » ; jamais « code impossible à copier » |
| 2 | Délai de grâce si le portail est injoignable | 15 jours, puis lecture seule |
| 3 | Données perdues au pire après un désastre | 24 h aujourd'hui ; viser 1 à 4 h |
| 4 | Disque non chiffré | refuser l'installation pour un vrai client |
| 5 | Perte d'une machine : 5 s tenues ou cible revue ? | décider après 50 passages |
| 6 | Version de base | cette branche part de `integration-v3` ; `correctifs-securite` contient en plus le maillage WireGuard (V7) et la restauration corrigée (V4) |
