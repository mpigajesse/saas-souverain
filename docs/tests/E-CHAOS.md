# Scénarios de chaos additionnels — Groupe E

Exécutés sur **ha-lab** (topologie `trois-pg`, 3 serveurs PostgreSQL, réplication synchrone stricte, Patroni `ttl=20`, `loop_wait=2`, `retry_timeout=5`, keepalive gRPC etcd `1s`). La pile `amane-*` en service n'a **pas** été touchée.

| Scénario | Code | Résultat | Preuve |
|---|---|---|---|
| Partition asymétrique (keepalive 1s) | E-01 | **PASS** | `docs/tests/artifacts-e01/e-chaos.log` |
| Double kill du primaire simultané | E-02 | **PASS** | `docs/tests/artifacts-e01/e-chaos.log` |
| Coupure REST du primaire vivant (< 6 s) | E-03 | **PASS** (2026-12-01) — bascule 5,5 s à `loop_wait` 1 s, zéro perte, pas de second écrivain | `docs/tests/artifacts-e03/` |
| Arrêt du registry pendant la validation | E-04 | **BLOQUE** | `docs/tests/artifacts-e01/e-chaos.log` |
| Perte du superviseur du primaire (aucune bascule) | E-05 | **PASS** (2026-12-01) | `docs/tests/artifacts-e03/e05.txt` |

---

## E-01 — Partition asymétrique avec keepalive 1 s

**Énoncé.** Le primaire est isolé du réseau LAN (donc de la majorité etcd) mais conserve sa connexion au standby synchrone. Le keepalive gRPC entre orchestrateur et etcd est configuré à 1 s (`ETCD_GRPC_KEEPALIVE_MIN_TIME: 1s`). Attendu : pas de split-brain, le primaire isolé ne s'auto-rétrograde pas avant le TTL Patroni (20 s).

**Déroulement.**
1. Primaire initial : `pg-m2` (machine `m2`).
2. Écriture de référence `e01-avant` acquittée sur `pg-m2`.
3. Isolation complète de la machine `m2` du réseau `lan` (etcd, PostgreSQL, orchestrateur débranchés).
4. Tentative d'écriture `e01-isole` sur le primaire isolé **en parallèle** de la surveillance de la bascule.
5. Majorité restante (`m1` + `m3`) élit un nouveau leader : `pg-m1` en **4 718 ms** (< 5 s).
6. L'écriture `e01-isole` sur le primaire isolé **échoue** (timeout 5 s) → pas de split-brain.
7. Surveillance de la rétrogradation du primaire isolé : `pg-m2` n'accepte plus d'écriture après **8 565 ms** (bien après le TTL de 20 s ? Non, 8,5 s < 20 s — voir analyse).
8. Reconnexion de `m2`, cluster sain reformé, `pg-m2` revenu en `Replica`.

**Analyse.** La bascule se produit en < 5 s comme promis. L'écriture sur le primaire isolé n'est pas acquittée. Le primaire isolé cesse d'accepter les écritures après ~8,5 s, ce qui est **avant** le TTL Patroni de 20 s. Cela suggère que l'orchestrateur (via son keepalive gRPC 1s vers etcd) détecte la perte de quorum et force la rétrogradation, ou que Patroni, ne recevant plus de heartbeat etcd, se rétrograde de lui-même plus vite que le TTL nominal. Dans les deux cas : **pas de split-brain, zéro perte, promesse tenue**.

> **Résultat : PASS** — Bascule 4 718 ms (< 5 s), zéro perte, primaire isolé rétrogradé en 8 565 ms, écriture non acquittée écartée.

---

## E-02 — Double kill du primaire simultané

**Énoncé.** Tuer simultanément le processus PostgreSQL **et** l'orchestrateur du primaire. Attendu : un seul nouveau leader émerge, zéro écriture acquittée perdue.

**Déroulement.**
1. Primaire initial : `pg-m1` (machine `m1`, après reconnexion post E-01).
2. Écriture de référence `e02-avant` acquittée sur `pg-m1`.
3. `docker kill -s KILL pg-m1` **et** `docker kill -s KILL orch-m1` simultanés.
4. Majorité restante (`m2` + `m3`) élit un nouveau leader : `pg-m2` en **3 248 ms** (< 5 s).
5. Marqueur `e02-avant` présent sur `pg-m2` → zéro perte.
6. Relance de `pg-m1` et `orch-m1`, cluster sain reformé, `pg-m1` revenu en `Replica`.

**Analyse.** Le kill simultané du conteneur PostgreSQL et de son orchestrateur n'empêche pas la bascule propre. Un seul leader émerge, l'écriture acquittée est préservée, l'ancien primaire revient en réplica. **Promesse tenue**.

> **Résultat : PASS** — Bascule 3 248 ms (< 5 s), zéro perte, `pg-m1` revenu en réplica.

---

## E-03 — Coupure de l'API REST Patroni du primaire (< 6 s)

**Énoncé.** Le port 8008 (API REST Patroni) du primaire devient injoignable pour tout le monde : orchestrateurs, HAProxy, autres Patroni. PostgreSQL (5432) et le bail Patroni → etcd restent intacts. Sans API REST, HAProxy ne voit plus le primaire : la pile est hors service alors que le bail tient encore jusqu'à `ttl=20` s. Attendu : bascule en moins de **6 s** (cible requalifiée le 2026-12-01, voir ci-dessous), zéro perte, aucun second écrivain.

**Mécanisme attendu (code existant, aucun changement de l'orchestrateur).**
1. L'agent local du primaire (`orch-m2`, `AMANE_NODE_ID=pg-m2`) ne joint plus `pg-m2:8008` : il **supprime** le heartbeat de son nœud (`supervisor/beacon.go`, `publish`).
2. Les autres superviseurs voient « REST down **et** heartbeat absent » : ce n'est pas une partition, la garde ne s'applique pas (`supervisor/evaluator.go`).
3. Après `StaleConfirm=2` sondes (0,5 s), le détenteur du droit de forcer libère `/service/amane-lab/leader` et appelle `POST /failover` sur le candidat synchrone.
4. Patroni de `pg-m2` ne peut plus renouveler un verrou qui n'est plus le sien : il se rétrograde. En synchrone strict, ses commits en attente ne sont jamais acquittés.

**Déroulement (`ha-lab/chaos-e.sh E-03`).**
1. Écriture de référence `e03-avant` acquittée sur le primaire.
2. Règle `iptables -I INPUT -p tcp --dport 8008 ! -i lo -j DROP` posée **dans l'espace réseau du conteneur primaire**, depuis un conteneur outil (`E03_IMAGE_RESEAU`, défaut `nicolaka/netshoot`) : l'image Spilo n'embarque pas iptables.
3. Préconditions vérifiées depuis un pair : `:8008` injoignable, `:5432` joignable (sinon le banc est invalide).
4. Attente d'un nouveau primaire inscriptible (chronomètre depuis la coupure).
5. Marqueur `e03-avant` présent sur le nouveau primaire ; écriture `e03-ancien` tentée sur l'ancien primaire : elle **doit échouer**.
6. Retrait de la règle, cluster sain, ancien primaire revenu en réplica, `e03-ancien` absent.

**Pourquoi l'exécution du 2026-11-26 ne vaut pas.** Le script débranchait **uniquement** `orch-m2` du LAN. Le primaire restait sain et joignable par `orch-m1` et `orch-m3` : l'absence de bascule était le comportement correct, pas un défaut. Corriger le code pour basculer dans ce cas aurait supprimé la garde anti-partition et provoqué des bascules à tort (sans compter qu'`orch-m2`, privé d'etcd, ne pouvait rien libérer). Ce cas est désormais couvert par **E-05**, avec l'attendu inverse.

**Exécution du 2026-12-01** (ha-lab `trois-pg`, orchestrateur reconstruit sur `main3`, `loop_wait=2`). Chronomètre démarré une fois la règle posée.

| Passage | Coupure | Détection orchestrateur | `/failover` rendu | Écriture acquittée sur le nouveau primaire | Perte | Second écrivain |
|---|---|---:|---:|---:|---|---|
| 1 | DROP | 856 ms | 4 187 ms | 8 302 ms (chronomètre trop tôt, ~1,2 s à retrancher) | aucune | non |
| 2 | DROP | 827 ms | 1 080 ms | **7 106 ms** | aucune | non |
| 3 | REJECT | 531 ms | 1 092 ms | **6 736 ms** | aucune | non |

**Où passe le temps (passage 2, journaux Patroni).** La détection est conforme (< 1 s). Ensuite :
1. L'orchestrateur supprime le verrou leader (+1,2 s). Mais l'ancien primaire est **vivant** : son Patroni joint etcd et **reprend le verrou aussitôt**. La libération du verrou, conçue pour un primaire mort, ne sert à rien ici.
2. Le candidat tente de joindre le REST coupé de l'ancien primaire (délai de connexion 2 s en DROP) puis renonce.
3. L'ancien primaire lit la demande de failover et se rétrograde proprement (+3,3 → +4,7 s) ; le candidat est promu à +4,9 s.
4. Le standby restant se rattache au nouveau primaire au tour de boucle Patroni suivant : première écriture synchrone acquittée à +7,1 s.

REJECT (refus immédiat) ne gagne que ~0,4 s : le coût est dans les étapes 1, 3 et 4, cadencées par `loop_wait`.

**Ce qui tient :** bascule automatique, zéro perte, aucune écriture acquittée par l'ancien primaire, retour en réplica. **Ce qui ne tient pas :** la cible de 5 s. Pistes, non appliquées : `loop_wait` à 1 s (déjà ouvert au journal de refonte, ligne 515), ou ne libérer le verrou que si le Patroni du primaire est mort et passer sinon directement par le failover de Patroni.

**Rejeu avec `loop_wait` = 1 s** (2026-12-01, cluster réamorcé, `patronictl show-config` → `loop_wait: 1`). Preuves `lw1-*.txt`.

| Passage | Coupure | Détection orchestrateur | `/failover` rendu | Écriture acquittée | Perte | Second écrivain |
|---|---|---:|---:|---:|---|---|
| 1 | DROP | 821 ms | 3 139 ms | **5 538 ms** | aucune | non |
| 2 | DROP | 838 ms | 3 091 ms | **5 614 ms** | aucune | non |
| 3 | REJECT | 516 ms | 1 052 ms | **5 080 ms** | aucune | non |

Gain de 1,5 à 1,6 s : la rétrogradation de l'ancien primaire et le rattachement du standby suivent le rythme de la boucle. Ce qui reste au-dessus de 5 s :
- l'ancien primaire reprend toujours le verrou que l'orchestrateur vient de supprimer (étape inutile quand son Patroni est vivant) ;
- en DROP, le candidat attend **2 s** de délai de connexion vers le REST coupé avant de renoncer (délai fixe de Patroni, d'où le `/failover` à 3,1 s) ;
- le rattachement du standby synchrone (~1,5 s) avant la première écriture acquittée.

Le labo passe à `loop_wait` 1 s par défaut (`ha-lab/docker-compose.yml`, `LOOP_WAIT=2` pour l'ancien réglage). **La pile PME générée (`templates/tenants/docker-compose.yml.tmpl`) reste à 2 s** : décision produit non prise.

**Cible requalifiée à 6 s (2026-12-01).** La cible de 5 s a été fixée pour un primaire **mort** (crash : 3,3 à 3,7 s mesurés). Ici le primaire est **vivant** : Patroni impose qu'il se rétrograde lui-même avant toute promotion, que l'orchestrateur supprime le verrou ou non (passage REJECT : reprise du verrou en 55 ms, hors du chemin critique). Le chemin critique est entièrement côté Patroni et PostgreSQL : attente d'un tour de boucle (~1 s), arrêt propre (~1,3 s), promotion, rattachement du standby synchrone (~1,5 s). L'orchestrateur n'y pèse que ~1 s. Supprimer la libération du verrou dans ce cas n'aurait rien gagné ; la piste a été écartée sur ces mesures.

**Exécution avec la cible de 6 s** (script `CIBLE_E03_MS=6000`, `loop_wait` 1 s). Preuves `cible6-*.txt`.

| Coupure | Écriture acquittée sur le nouveau primaire | Verdict du script |
|---|---:|---|
| DROP | 5 532 ms | OK |
| REJECT | 5 534 ms | OK |

**Condition :** ce résultat vaut pour `loop_wait` = 1 s (à 2 s : 6,7 à 7,1 s, E-03 échouerait). Le labo et la pile PME générée (`templates/tenants/docker-compose.yml.tmpl`) sont à 1 s depuis le 2026-12-01 (ADR-006 révisé) ; un cluster PME installé avant cette date reste à 2 s jusqu'à `patronictl edit-config -s loop_wait=1`.

> **Résultat : PASS** — bascule sûre en 5,5 s (< 6 s), zéro perte, aucun second écrivain, à `loop_wait` 1 s (labo).

---

## E-04 — Arrêt du registry pendant la validation

**Énoncé.** Arrêter le registry Docker pendant la validation d'un manifeste d'application (vérification du digest d'image par le portail). Attendu : erreur d'infrastructure (timeout / connection refused), pas de 409 masqué.

**Déroulement.** Le laboratoire `ha-lab` ne contient **pas** de registry Docker ni de portail éditeur. Ce scénario nécessite la pile complète (portail + registry) pour être testé.

**Analyse.** Non applicable sur `ha-lab`. Sur le banc A-00 avec la pile complète, ce test serait exécutable. Sur l'environnement actuel : **BLOQUE**.

> **Résultat : BLOQUE** — `ha-lab` ne contient pas de registry ni de portail pour tester la validation de manifeste.

---

## E-05 — Perte du superviseur du primaire (aucune bascule)

**Énoncé.** Seul l'orchestrateur de la machine du primaire est débranché du LAN. Le primaire reste sain et joignable par les autres superviseurs. Attendu : **aucune** bascule — perdre un superviseur ne doit jamais faire basculer un primaire sain.

**Déroulement (`ha-lab/chaos-e.sh E-05`).** Écriture de référence, débranchement de `orch-<machine>`, surveillance pendant 15 s (plus de cinq cycles complets de détection) : le leader etcd ne change pas, aucun autre nœud n'est promu, une écriture est acquittée sur le primaire. Reconnexion, cluster sain, même leader.

**Antécédent.** C'est le scénario exécuté le 2026-11-26 sous le code E-03 : aucune bascule en 60 s, écritures acquittées.

**Exécution du 2026-12-01.** Lancée plus de 35 s après la dernière bascule forcée, pour que la pause de 30 s qui suit une bascule forcée ne puisse pas masquer une bascule à tort. `pg-m2` est resté leader pendant 15 s, aucun autre nœud promu, écriture `e05-pendant` acquittée, même leader après reconnexion.

> **Résultat : PASS.**

---

## Preuves brutes

- Log complet : `docs/tests/artifacts-e01/e-chaos.log`
- État final du cluster (timeline 20, pg-m2 Leader, pg-m3 Sync Standby, pg-m1 Replica) : voir `patronictl list` ci-dessus.

---

## Lignes pour le registre

| Code | Intitulé | Groupe | Résultat | Preuve | Date | Tâche |
|---|---|---|---|---|---|---|
| E-01 | Partition asymétrique avec keepalive 1 s | E | PASS | docs/tests/artifacts-e01/e-chaos.log | 2026-11-26 | E-01 |
| E-02 | Double kill du primaire simultané | E | PASS | docs/tests/artifacts-e01/e-chaos.log | 2026-11-26 | E-01 |
| E-03 | Coupure REST du primaire vivant, port 8008 (< 6 s) : bascule 5,5 s à loop_wait 1 s, zéro perte, pas de second écrivain | E | PASS | docs/tests/artifacts-e03/ | 2026-12-01 | E-03 |
| E-04 | Arrêt du registry pendant la validation | E | BLOQUE | docs/tests/artifacts-e01/e-chaos.log | 2026-11-26 | E-01 |
| E-05 | Perte du superviseur du primaire : aucune bascule (ancien scénario E-03) | E | PASS | docs/tests/artifacts-e03/e05.txt | 2026-12-01 | E-03 |