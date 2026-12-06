# Fiche des défauts — campagne de viabilité `v3-banc-2` (2026-12-04 → 06)

Une fiche par défaut constaté. Aucun correctif n'a été appliqué **pendant** la campagne (règle 7) : chaque
défaut est noté, puis corrigé dans une branche dédiée et re-testé.

Statuts : **OUVERT** (à corriger), **ARBITRAGE** (décision d'équipe/offre), **LIMITE** (à écrire dans l'offre),
**FERMÉ** (non reproduit ou corrigé).

---

## DEF-01 — Licence non contrôlée avant l'entrée dans etcd (maillage) — **OUVERT, critique**

- **Constat (V9c / doute 2)** : avec le maillage WireGuard actif, un 3ᵉ serveur est entré dans le cluster
  (`etcdctl member list` 3 → 4) alors que la licence ne comptait que 2 postes. Le contrôle de licence
  n'est pas fait avant l'ajout du membre etcd.
- **Preuve** : `preuves/2026-12-05/v9-v11.md` (§ V9c), `preuves/2026-12-04/doutes/` (doute 2).
- **Impact** : contournement de licence ; perturbation du quorum (etcd 4 membres) ; un serveur non payé
  peut participer au cluster.
- **Correctif proposé** : dans le chemin d'amorçage `maillage`, vérifier la licence (et le nombre de sièges)
  **avant** tout `member add` etcd ; refuser et journaliser sinon. Test de régression : 3ᵉ serveur avec licence
  de 2 → refus, etcd reste à 3.
- **Branche** : à créer après la campagne (`fix/licence-maillage`), puis rejouer V9c.

## DEF-02 — V1 : bascule du primaire au-delà de 5 s — **ARBITRAGE, majeur**

- **Constat** : 50 coupures réelles du primaire → **9/50** sous le seuil de 5 s. Médiane **5,7 s**, pire **7,1 s**.
  **0 écriture perdue sur 83 395**.
- **Preuve** : `preuves/2026-12-05/porte2/v1-coupure`.
- **Impact** : la promesse « ≤ 5 s » est fausse sur VM ; l'indisponibilité perçue est de 5–7 s.
- **Décision 5 (README)** : soit relever la cible à **6 s** (mesuré : 6 s couvre la médiane, pas le pire),
  soit optimiser le chemin Patroni (le `loop_wait`/TTL pèse ~2 s). **Ne pas déplacer le seuil après coup** :
  la décision doit être ratifiée par l'équipe, puis le seuil figé avant un nouveau passage.

## DEF-03 — V9b : portail injoignable, licence expirée sans effet — **OUVERT, moyen**

- **Constat** : portail coupé + licence expirée → l'état reste « Inconnu », l'application continue (pas de
  lecture seule). La grâce de 15 jours (décision 5) n'est pas appliquée dans ce cas.
- **Preuve** : `preuves/2026-12-05/v9-v11.md` (§ V9b).
- **Impact** : une PME peut continuer indéfiniment sans portail ; la promesse « expiration » n'est tenue que
  portail joignable.
- **Correctif proposé** : cache signé du dernier état de licence + date de dernière vérification ; au-delà de
  la grâce → lecture seule. Test : portail coupé N jours → bascule en lecture seule au jour N+1.

## DEF-04 — V6b : pas de CSP, exfiltration possible par le navigateur — **LIMITE, moyen**

- **Constat** : une application malveillante ne sort pas côté serveur (V6a PASS), mais une page ouverte dans
  le navigateur de l'utilisateur peut exfiltrer par script (aucune règle CSP).
- **Preuve** : `preuves/2026-12-05/v5-v8.md` (§ V6b).
- **Impact** : la promesse « l'application ne peut rien exfiltrer » est fausse **par le navigateur**.
- **Correctif proposé** : en-têtes `Content-Security-Policy` (au minimum `default-src 'self'; connect-src 'self'`)
  sur le proxy d'application ; documenter la limite résiduelle (le navigateur reste un canal).

## DEF-05 — V8 : disque non chiffré, données lisibles au repos — **ARBITRAGE, majeur**

- **Constat** : canari lisible sur le disque d'une machine « volée » (pas de chiffrement au repos).
- **Preuve** : `preuves/2026-12-05/v5-v8.md` (§ V8).
- **Impact** : vol de machine = fuite de données.
- **Décision 7** : refuser l'installation pour un vrai client sans chiffrement de disque (LUKS) ; à intégrer
  à l'installeur ou à l'offre.

## DEF-06 — C9a / listmonk : gel à ~100 demandes simultanées, non signalé — **LIMITE, moyen**

- **Constat** : listmonk gèle au-delà d'environ 100 demandes simultanées (pool de 25 connexions DB) ; le nœud
  ne signale pas l'application comme indisponible (`/health` répond encore). V14 : p95 24 s (lecture) et 30 s
  (écriture), 12,3 % d'erreurs **pendant le `calme` 24 h** (double charge).
- **Preuve** : `preuves/2026-12-05/v14.md`.
- **Impact** : l'application devient inutilisable sous charge alors que le socle reste sain ; l'utilisateur
  n'est pas alerté.
- **Correctif proposé** : sonde applicative réelle (requête DB + page), alerte/redémarrage ; dimensionner le
  pool (`LISTMONK_DB__MAX_OPEN_CONNS`) selon la machine ; documenter les limites par application.

## DEF-07 — `/mnt/data` en `fuseblk` : permissions ignorées — **LIMITE, opérationnel**

- **Constat** : sur la machine de campagne, `/mnt/data` est monté en `fuseblk` → **tout est 777**, `chmod 600`
  sans effet. Les secrets du PC ont été déplacés vers `/home/jose/.amane-campagne/` (ext4, 700/600 réels).
- **Impact** : un secret écrit sur un tel montage est lisible par tous les comptes locaux. Ce n'est pas un
  défaut du produit, mais une règle d'exploitation à retenir (ne jamais stocker de secret sur un montage
  sans permissions Unix).
- **Action** : faite pour la campagne ; à rappeler dans la doc d'installation.

## DEF-08 — V13 : témoin Linux non revenu seul après redémarrage — **FERMÉ sur le banc**

- **Constat initial (campagne 1)** : un témoin Linux n'était pas revenu seul après redémarrage (etcd sans
  réseau), cause non prouvée.
- **Banc v3-banc-2** : `redemarrage_temoin` ×20 → **PASS** (0,3 s), `extinction_generale` ×20 et
  `extinction_decalee` ×5 → PASS. Non reproduit.
- **Statut** : fermé sur ce banc ; à surveiller si l'environnement change (image, réseau).

## DEF-09 — Stockage du banc : qcow2 sur un NTFS FUSE à 98 % → micro-gels — **DÉFAUT DE BANC**

- **Constat (V12c, 2026-12-06)** : le `calme` 24 h a mesuré 3 interruptions (6,51 s, 3,22 s, 1,22 s) alors que
  **0 écriture n'a été perdue** et qu'**aucune bascule** n'a eu lieu (Timeline 182 stable). Les deux écrivains
  s'arrêtent **au même instant** et le témoin etcd (m3) signe un disque lent au même moment :
  `leader failed to send out heartbeat on time … likely from slow disk` (764 ms de dépassement).
- **Cause** : les images qcow2 des 3 VM sont sur `/mnt/data`, un **fuseblk NTFS à 98 %** (28 Go libres),
  `cache=none`. Le support est commun aux trois machines ; ses gels se propagent à la fois au primaire, au
  secondaire et au témoin. Ce n'est pas un défaut du produit (le cluster est resté sain, sans perte).
- **Preuve** : `preuves/2026-12-06/calme-24h/ANALYSE.md` (+ `trous.txt`, `essais.jsonl`, `perdues.txt` vide).
- **Impact** : V12c = **FAIL** au seuil de 2 s, et V1 (médiane 5,7 s) peut être gonflé par les mêmes gels. Le
  verdict « ne tient pas 24 h » ne peut pas être imputé au code tant que le banc n'est pas sur un disque local.
- **Correctif (banc)** : placer les qcow2 sur ext4/XFS local, avec de la marge (pas 98 %). À défaut, re-mesurer
  une nuit sur un support sain ; ne pas déplacer le seuil.

## DEF-10 — `bg_mon` redémarre en boucle toutes les secondes — **DÉFAUT D'IMAGE**

- **Constat** : sur m1, le background worker `bg_mon` (dans `shared_preload_libraries`) échoue à se lier à
  `:::8080` (`evhttp_bind_socket_with_handle() failed`) et redémarre **une fois par seconde** ; ~130 000
  lignes de log CSV depuis le 2026-12-04 22:17. Un autre processus occupe le port 8080.
- **Impact** : bruit de journal, travail inutile, usure des logs ; aucun effet sur les données constaté.
- **Correctif proposé** : retirer `bg_mon` de `shared_preload_libraries` (PoWA non utilisé) ou lui donner un
  port libre ; vérifier ce qui écoute sur 8080 dans l'image.

## DEF-11 — Perte totale : l'installeur ne peut pas reformer le cluster — **DÉFAUT INSTALLEUR**

- **Constat (V4, 2026-12-06)** : après destruction des trois VM, le portail garde les **annonces de maillage**
  (`AnnonceMaillage`) de l'ancien cluster. Désactiver les machines (`is_active=false`) ne les efface pas. La
  première machine réinstallée voit `cluster-status` à 0 serveur actif (donc `NODE_MODE=active`) mais le
  maillage refuse de créer un code : « d'autres machines de la PME sont déjà installées : saisir le code de
  cluster ». L'installeur ne propose alors qu'un code à saisir — qu'aucune machine perdue ne peut fournir — et
  `docker compose up` échoue (`amane-maillage` unhealthy).
- **Cause** : l'orchestrateur possède bien l'action explicite `-nouveau-cluster` (« créer un nouveau code même
  si d'anciennes machines sont annoncées »), mais **l'installeur ne l'expose pas** ; le portail ne nettoie pas
  les annonces quand l'administrateur désactive les machines.
- **Contournement utilisé** : `docker compose run --rm --no-deps amane-maillage maillage … -nouveau-cluster`
  une fois (machine 1, nouveau code, anciennes annonces ignorées — « sceau incorrect »), puis relance de
  l'installeur (qui voit `-enrolee` → 0 et démarre la pile).
- **Impact** : une PME qui perd toutes ses machines ne peut pas réinstaller le serveur 1 par la procédure
  normale ; il faut une commande manuelle non documentée. C'est précisément le scénario V4.
- **Correctif proposé** : dans l'installeur, si `cluster-status` ne liste aucun serveur actif mais que le
  maillage voit des annonces, proposer explicitement « nouvelle installation après perte totale ? » et passer
  `-nouveau-cluster` ; ou purger `AnnonceMaillage` quand l'administrateur désactive toutes les machines d'un
  tenant (avec confirmation).
- **Preuve** : `preuves/2026-12-06/v4.md` (échec 15:36:07, contournement 15:38:06, réinstallation OK).


## DEF-12 — `ss-node status` ignore la récupération configurée par la console — **DÉFAUT D'AFFICHAGE**

- **Constat (V4, 2026-12-06)** : après restauration, la console affiche « ✓ Configurée le 06/12/2026 par campagne —
  jeu de parts A773FF50 » (table `amane.recuperation` : `configuree`), mais `docker exec ss-node ss-node status`
  répond « Récupérat.: non configurée ». Le statut CLI lit `config.recovery_blob_hex`, renseigné uniquement par
  l'ancien chemin interactif `ss-node init --first` ; la configuration par la console (le chemin normal) stocke le
  blob en base et sur le relais, sans toucher ce champ.
- **Impact** : un exploitant qui vérifie l'état par la CLI croit à tort que la récupération n'est pas configurée
  (risque de la reconfigurer, ou de croire la perte irrécupérable). Aucun effet sur la récupération elle-même
  (V4 : récupération réussie).
- **Correctif proposé** : dans `cmd/status.rs`, interroger la table `recuperation` (comme le fait la console) au
  lieu de `config.recovery_blob_hex` ; garder le champ pour la compatibilité mais ne plus en dépendre.
- **Preuve** : `preuves/2026-12-06/v4.md`.


---

## Notes d'exploitation (pas des défauts produit)

- **Jeton d'API listmonk** : stocké **haché (SHA-256)** en base et affiché **une seule fois** à la création via
  l'UI. Un jeton inséré à la main doit être haché puis l'application redémarrée (cache mémoire). Jeton de
  campagne : `/home/jose/.amane-campagne/.banc-jeton` (600, hors dépôt).
- **Incident doute 2** : après ajout/retrait d'un 4ᵉ serveur, `serveurs_installes` est resté à 3 →
  `synchronous_mode_strict` bloquait les écritures. Restauration d'admin documentée :
  `etcdctl put /amane/config/serveurs_installes 2` + redémarrage des orchestrateurs. Ce n'était pas un défaut
  de la fusion.
- **Jeton d'enregistrement du tenant** exposé dans le transcript de la campagne → **à régénérer** après la
  campagne.
