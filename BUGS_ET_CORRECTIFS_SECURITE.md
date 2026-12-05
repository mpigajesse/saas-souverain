# Bugs et correctifs de sécurité — AMANE V3

Document de suivi des failles de sécurité relevées sur la branche `main3` et de
leur correction. Il est tenu à jour **après chaque correctif** : bilan, preuve
avant/après, commit.

- **Ouvert le** : 2026-12-01
- **Base** : `main3` @ `2127715` (fusion de la campagne de tests du 2026-11-25)
- **Branche de travail** : `correctifs-securite`, créée le 2026-12-01 depuis
  `main3` @ `adfd372` (elle contient tous les correctifs déjà faits, aussi
  présents sur `main3`) ; les correctifs suivants y sont poussés
- **Sources** : `docs/tests/REGISTRE.md`, `docs/tests/{C-CRYPTO,N-NOEUD,R-RELAIS,D-PORTAIL,SECURITE,SOUVERAINETE,L-02-12}.md`,
  plus une relecture du code (points marqués « hors campagne »).

### Légende

| Statut | Sens |
|---|---|
| 🔴 Ouvert | Faille présente dans le code actuel |
| 🟡 En cours | Correctif en cours d'écriture |
| 🟢 Corrigé | Correctif écrit **et** prouvé par un test (avant : échec, après : succès) |
| ⚪ À arbitrer | Pas un défaut de code : une décision de produit ou d'architecture est nécessaire |

| Gravité | Sens |
|---|---|
| **Critique** | Exploitable depuis le réseau sans prérequis difficile, impact sur les données ou le contrôle |
| **Élevée** | Exploitable avec un prérequis (jeton valide, identifiant connu, accès local) ou impact fort sur l'intégrité |
| **Moyenne** | Défense en profondeur, durcissement, ou impact limité |
| **Faible** | Écart de conformité sans impact de sécurité |

---

## 0. Synthèse au 2026-12-03

| État | Nombre | Points |
|---|---:|---|
| 🟢 Corrigé | 24 | F1, D-01, D-02, D-03, D-05, D-06, S1, S2 (a + b), S5, C-02, C-05, C-06, N-01 (équipe), N-03, F5, CI-01, CI-02, VULN-01, VULN-02, D-02b/c, R-01 (plan amendé), ED-01, REP-01, REST-01 |
| 🟡 Corrigé en partie | 11 | APP-01 (console sur son port : actif après publication des images et réinstallation), F2 (liaison `NODE_IP`, pare-feu Windows), F2b (maillage WireGuard prêt et prouvé, désactivé par défaut), F3 (fichiers, jeton du relais), F4 (application), F1b, F3b et F4b (faits, actifs à la publication des images), S3 (bascule prête : `HTTPS_SEUL` ; nœud : HTTPS, import et « HTTPS seul » faits, à publier), REG-01 et S4 (registre : écriture fermée, accès par tenant en HTTPS prêt, bascule avec S3c) |
| 🔴 Ouvert | 0 | — |
| ⚪ Tranché sans code / à tester | 3 | A-09 (contrat), F6 (avertissement conservé), L-12 (disque chiffré, banc) |

**Registre de la campagne** : groupes **C 6/6**, **N 6/6**, **D 6/6**, HA 6/6
en PASS (R : 2/3, R-01 à arbitrer). Suites : Django **247 tests** (SQLite ; 196
rejoués aussi sur PostgreSQL), `orchestrator-go` **15 paquets**, Rust `spike` (5 paquets) et
`core-rust` verts.

**Ce qui reste demande une décision ou le banc, pas seulement du code** :
1. **Lot 4** : F2b, activer le maillage (`MAILLAGE_WIREGUARD`) après
   publication des images et réinstaller les clusters du banc ; bascule HTTPS au
   banc, dans l'ordre donné par `.env.example` (S3c, REG-01, S4) ; certificat de la console `ss-node` ;
2. **Publication des images** (`scripts/publier-pile.sh`) : elle active seule
   F1b, F3b et F4b, et corrige REST-01 (image du nœud à reconstruire avant) ;
   relancer ensuite les installeurs des PME ;
3. **Banc** : L-12 (LUKS), mesure RSS
   de N-04, rejeu de l'audit A-05 ;
4. **Arbitrages** : **tous tranchés le 2026-12-01** par formulaire (section 5).

**Décisions du 2026-12-01** ([formulaire](https://claude.ai/artifact/H5c9gcLiEuDtN7ZT53UaFc)) :
S3 et S5 selon la recommandation ; F3b à la prochaine publication ; F4b au
prochain banc ; A-09 par le contrat ; **F6 : avertissement conservé** ;
**D-02b/D-02c : lecture seule à l'expiration**, alertes à J-30 et J-7 ;
R-01 : 401 conservé ; CI-02 : référence `main3`.

---

## 1. Tableau de bord

| ID | Domaine | Problème (résumé) | Gravité | Lot | Statut |
|---|---|---|---|---|---|
| F1 | Exposition réseau | pgadmin ouvert sur toutes les interfaces, sans connexion (mode bureau), avec tous les mots de passe PostgreSQL dans son environnement | Critique | 2 | 🟢 Corrigé (`bd0ba02`) |
| F1b | Secrets | Le volume `secrets` reste monté dans pgAdmin : le fichier des mots de passe du cluster y est lisible (mode 0644) par son processus | Moyenne | 2 | 🟡 Fait et prouvé ; actif dès la publication des images (`pile.json` au niveau 2) |
| F2 | Exposition réseau | etcd, PostgreSQL, Patroni sur `0.0.0.0` ; pare-feu ouvert à tout le LAN par les installeurs ; `ALLOW_NOSSL` | Critique | 2 (+4) | 🟡 Liaison à `NODE_IP` et pare-feu Windows corrigés (`de18341`) ; filtrage Linux : F2b ; authentification et TLS : lot 4 |
| F2b | Exposition réseau | Linux : ufw et firewalld ne filtrent pas les ports publiés par Docker ; aucune restriction de source n'est effective | Élevée | 4 | 🟡 Maillage WireGuard prêt, désactivé par défaut ; prouvé sur trois machines simulées. Reste : publier, activer, réinstaller les clusters |
| D-01 | Contrôle d'accès | Une machine d'un tenant peut être réécrite avec le jeton d'un autre tenant | Élevée | 1 | 🟢 Corrigé (`3baef99`) |
| S1 | Authentification | Aucune limite de tentatives sur le portail (login, inscription, routes à jeton) | Élevée | 1 | 🟢 Corrigé (`c06eb75`) |
| S3 | Transport | Pas de TLS : portail, console `ss-node`, relais en HTTP ; cookies non `Secure` | Élevée | 4 | 🟡 Portail, registre et relais : S3a, S3b et S3c faits, un seul réglage à activer (`HTTPS_SEUL`) après réinstallation des PME. Nœud (S3d) : console en HTTPS, import sur les postes, « HTTPS seul » ; liens du portail suivant l'état de chaque serveur ; restent la publication et les vraies machines |
| C-02 | Cryptographie | X25519 : clé publique de petit ordre acceptée, DEK scellée avec un secret nul | Élevée | 3 | 🟢 Corrigé (`4563934`) |
| S2 | Secrets | Jeton d'enregistrement dans l'URL, non révocable ; il donne le compose, donc le jeton du relais | Élevée | 2 | 🟢 Corrigé : S2a en-tête (`91725ff`), S2b rotation (`d134c53`) ; le compose ne donne plus le jeton du relais depuis F3 |
| D-02 | Contrôle d'accès | Licence expirée acceptée | Élevée | 1 | 🟢 Corrigé (`fa273f1`) |
| N-01 | Disponibilité | Deux leaders simultanés non détectés par la garde de quorum | Élevée | 3 | 🟢 Corrigé (`b8e0f2a`, équipe) |
| D-03 | Contrôle d'accès | Comptage des sièges non atomique (course) | Moyenne | 1 | 🟢 Corrigé (`022077e`) |
| C-05 | Intégrité | Journal : trame tronquée ignorée, longueur `0xFFFFFFFF` → allocation de 4 Gio | Moyenne | 3 | 🟢 Corrigé (`6e9a6cc`) |
| C-06 | Intégrité | Journal : régression d'époque acceptée | Moyenne | 3 | 🟢 Corrigé (`6e9a6cc`) |
| CI-01 | Intégrité du socle | Aucune CI n'exécute les tests Rust : le socle crypto et le journal ne sont pas surveillés ; les tests C-02, C-05, C-06 échouent sans que rien ne le signale | Moyenne | 3 | 🟢 Corrigé (`0750d11`) |
| CI-02 | Intégrité | Les workflows `build-go`, `integration-tests`, `proto-contract` et `security-scan` ne se déclenchent que sur `main` : rien ne vérifie `main3`, la branche de travail (régressions `lanceur` et compilation du nœud passées inaperçues) | Moyenne | 3 | 🟢 Corrigé : quatre workflows étendus, couverture, buf et vulnérabilités remis au vert (voir journal) |
| VULN-01 | Dépendances | `golang.org/x/net` 0.55.0 : six vulnérabilités HTTP/2 atteignables par le serveur gRPC de l'orchestrateur (GO-2026-6617, 6612, 6611, 6610, 6603, 5026) | Élevée | 3 | 🟢 Corrigé : 0.60.0 |
| VULN-02 | Dépendances | `google.golang.org/grpc` 1.82.1 : GO-2026-6348 et GO-2026-6443 (crash du serveur gRPC sur en-tête `authority`/`Host` manquant), atteignables depuis `grpc.Server.Serve` | Élevée | 3 | 🟢 Corrigé : 1.83.2 |
| F3 | Secrets | Jetons lisibles par tout compte local : `.env` et compose en 644 (Linux) ou hérités de `ProgramData` (Windows) ; jeton du relais dans le compose ; jeton d'enregistrement en argument de ligne de commande | Élevée | 2 | 🟡 Fichiers et compose corrigés (`c3242ef`) ; argument : F3b |
| F3b | Secrets | Jeton d'enregistrement passé en argument (`-jeton=`) à `amane-init` et `amane-temoin` : visible par `ps` pour tout utilisateur de l'hôte Linux | Moyenne | 2 | 🟡 Fait et prouvé ; actif dès la publication des images (`pile.json` au niveau 2) |
| F4 | Confinement | `ss-node`, application, etcd, PostgreSQL en root, sans `cap_drop` | Moyenne | 2 | 🟡 Application durcie (`14035c8`) ; services du cluster faits (F4b) |
| F4b | Confinement | `ss-node`, etcd, Spilo, orchestrateur : root, sans `no-new-privileges` ni retrait de capacités | Moyenne | 2 | 🟡 Fait et prouvé sur trois machines simulées ; actif dès la publication des images. L'application tierce garde le compte de son image (décision) |
| D-05 | Confinement | Validateur de manifeste trop permissif (chemins système, schémas d'URL) | Moyenne | 1 | 🟢 Corrigé (`78d4749`) ; commande non filtrée (décision D-05c) |
| D-06 | SSRF / robustesse | Vérification d'image : redirections suivies ; 401/403/500 lus comme « image absente » | Moyenne | 1 | 🟢 Corrigé (`280aa0f`) |
| S4 | Chaîne d'approvisionnement | Registre en HTTP (`insecure-registries`) | Moyenne | 4 | 🟡 HTTPS prêt (`REGISTRE_TLS`), prouvé sous Linux ; bascule avec S3c, Windows à valider au banc |
| REG-01 | Contrôle d'accès | Registre sans authentification, publié sur `0.0.0.0:5000` avec suppression activée : toute machine du réseau lit les images de **tous** les éditeurs tiers, en envoie et en supprime | Élevée | 4 | 🟡 Envoi, suppression et liste fermés au réseau ; accès par tenant prêt en HTTPS ; lecture HTTP par digest jusqu'à S3c |
| ED-01 | Exposition réseau | Pile de l'éditeur : etcd et Patroni sans authentification, PostgreSQL du portail (`postgres`/`postgres`), Grafana (`admin`/`admin`) et Prometheus publiés sur toutes les interfaces | Critique | 4 | 🟢 Corrigé : liés à `127.0.0.1` |
| REP-01 | Fiabilité | Réplication multi-site : une opération locale survenue pendant un envoi sort de la file sans avoir été transmise (accusé comparé à une position au lieu d'une séquence) | Moyenne | 3 | 🟢 Corrigé |
| REST-01 | Fiabilité | Après une restauration, toutes les tables appartiennent à `postgres` : ni le nœud ni l'application hébergée n'ont plus accès à leurs données | Élevée | 3 | 🟢 Corrigé ; image du nœud à republier |
| APP-01 | Confinement | L'application hébergée et la console du nœud avaient la même origine (`<serveur>:9001`) : un script de l'application, dans le navigateur d'un administrateur connecté à la console, y émettait et **lisait un code d'enrôlement**, donc obtenait la DEK (attaque rejouée dans Chromium) | Élevée | 4 | 🟡 Console sur son port (9002), attaque bloquée ; actif après publication de l'image du nœud et réinstallation des PME |
| S5 | Exposition | Portail servi par `runserver` (serveur de développement Django), API publiée sur `0.0.0.0:8000` | Moyenne | 4 | 🟢 Corrigé : gunicorn, cache partagé des limites, 8000 sur 127.0.0.1 |
| F6 | Secrets | AK du nœud en clair dans `node-data/config.toml` | Moyenne | — | ⚪ Risque accepté (décision du 2026-12-01 : avertissement conservé) |
| R-01 | Conformité | Relais : 401 au lieu de 403 pour le jeton d'un autre tenant (isolation tenue) | Faible | 3 | 🟢 Conforme : 401 conservé, plan amendé (décision du 2026-12-01) |
| A-09 | Propriété intellectuelle | Le code de l'éditeur tiers est extractible par la PME | — | — | ⚪ Tranché : protection par le contrat (décision du 2026-12-01) |
| D-02c | Contrôle d'accès | À l'expiration d'une licence, le cluster en service continue d'écrire ; rien ne l'affiche | Moyenne | 1 | 🟢 Corrigé : échéance et alertes au portail, lecture seule par le nœud primaire |
| L-12 | Chiffrement au repos | Chiffrement de disque jamais testé (banc sans LUKS) | — | 5 | ⚪ À tester |
| N-03 | Authentification | Brute force des codes d'enrôlement | Élevée | — | 🟢 Corrigé (`00066a6`, `57c2a1f`) ; contournement par `X-Forwarded-For` fermé (`89b614f`) |
| F5 | Authentification | Compte `admin/admin` par défaut | Élevée | — | 🟢 Corrigé (mot de passe aléatoire, `spike/node/src/auth/mod.rs:161`) |

### Requalifications après relecture du code

La campagne classait D-05 et D-06 en failles majeures. La lecture du code les
ramène à **Moyenne** :

- **D-05** — les volumes du manifeste sont rendus en **volumes nommés**
  (`app-<nom>:<chemin>`, `templates/tenants/docker-compose.yml.tmpl:244`), jamais
  en montages de l'hôte. Un manifeste qui déclare `/var/run/docker.sock` monte un
  volume **vide** à cet endroit dans le conteneur : il n'obtient **pas** le
  socket Docker de l'hôte. De même, `sh -c curl …` ne sort pas (réseau
  `internal`), et `file://` dans `DATABASE_URL` n'est lu que par l'application
  elle-même. Le validateur reste à durcir (défense en profondeur : si le gabarit
  passait un jour aux montages de l'hôte, la faille deviendrait critique).
- **D-06** — l'URL interrogée vient des réglages (`REGISTRY_INTERNAL_URL`), pas
  de l'utilisateur. La redirection vers `169.254.169.254` suppose un registre
  déjà compromis. Le mauvais classement 401/500 → 409 est un défaut de
  robustesse.

À l'inverse, **F2** est aggravé : les installeurs ouvrent le pare-feu sur
2379, 2380, 5432, 8008 et 5050 **pour toute source**
(`install-linux.sh.tmpl:170`, `install-windows.bat.tmpl:243-246`). etcd n'ayant
pas d'authentification, tout poste du LAN peut écrire dans le DCS et forcer une
bascule.

### Contrôles de sécurité qui tiennent

Testés pendant la campagne et conformes ; ils ne demandent pas de correctif
mais doivent rester verts après chaque lot (non-régression).

| Test | Groupe | Ce qui est prouvé |
|---|---|---|
| C-01 | Socle crypto | Une part Shamir altérée reconstruit une fausse KEK, mais l'AEAD de `unwrap_dek` la rejette (`DecryptionFailed`) |
| C-03 | Socle crypto | Sealed box tronquée (0/31/32/79 octets) → `InvalidSealedBox` ; clé éphémère altérée → `DecryptionFailed` ; aucun panic |
| C-04 | Socle crypto | `Dek`, `Kek`, `ShamirShare`, `SecretAccessKey` : 32 octets à zéro après `drop` (`ZeroizeOnDrop`) |
| N-02 | Nœud | Ancien primaire revenu (timeline inférieure) : fencé, écriture interdite, sauvegarde annulée |
| N-05 | Nœud | Blob altéré d'un bit → déchiffrement en échec **avant** `pg_restore` |
| N-06 | Nœud | Proxy : en-têtes hop-by-hop retirés, console `/amane/admin` isolée de l'application, 502 si application absente |
| R-02 | Relais | Coupure TCP à 20 % d'un blob de 500 Mo : aucun fichier partiel, `GET` = 404 |
| R-03 | Relais | Blob déplacé sous un autre nom de base refusé : l'en-tête tenant/base/date est authentifié par l'AEAD |
| D-04 | Portail | Compose généré : réseau `internal`, application sans port publié, PostgreSQL et etcd hors de son réseau |
| A-05 | Pile | Application sans Internet ni accès à l'hôte ; aucun conteneur privilégié ni socket Docker ; secrets de la pile non montés dans l'application ; écriture refusée sans quorum |

---

## 2. Description des problèmes

### 2.1 Contrôle d'accès

**D-01 — Usurpation d'installation.** `devices/api_register.py:189` fait
`Device.objects.get_or_create(installation_id=…)`. `installation_id` est unique
globalement : la machine du tenant A est retrouvée et mise à jour (nom d'hôte,
`node_addr`, rôle) sans vérifier que `device.tenant` est le tenant du jeton.
Prérequis de l'attaquant : un jeton valide (n'importe quel client) et
l'`installation_id` de la victime. Effet : détournement de l'adresse annoncée
du nœud, rétrogradation forcée d'un primaire (l. 231-237).

**D-02 — Licence expirée.** `api_register.py:145` choisit
`licenses.filter(is_active=True)` sans comparer `expires_at` (`DateField`,
nullable) à la date du jour.

**D-03 — Sièges concurrents.** `get_or_create`, puis `count`, puis
désactivation, sans transaction ni verrou. Sous SQLite : deux refus, zéro
siège ; sous PostgreSQL (READ COMMITTED) : probablement deux acceptations.

### 2.2 Authentification et secrets

**S1 — Pas de limite de tentatives (hors campagne).** Aucune classe de
throttling DRF, aucun `django-axes`. Concerne `api/auth.py` (`login_view`,
`register_view`) et les routes `AllowAny` à jeton : `devices/api_register.py`,
`devices/api_cluster_status.py`, `tenants/api_pme.py`, `dashboard/api_images.py`.

**S2 — Jeton d'enregistrement (hors campagne).** Le jeton circule en paramètre
d'URL (`?token=`), donc dans les journaux d'accès, les proxys et l'historique
du shell. Il ouvre : la topologie du cluster (`cluster-status`), l'image du
nœud, le compose (qui contient `RELAY_AUTH_TOKEN` en clair). Il n'existe aucun
moyen de le changer : une fuite est définitive.

**F3 — Jetons en environnement.** `docker-compose.yml.tmpl:195,200` : visibles
par `docker inspect`, et `RELAY_AUTH_TOKEN` écrit en dur dans le fichier.

**F6 — AK en clair.** `secret_key_hex` dans `node-data/config.toml`. Seul le
chiffrement de disque la protège à froid.

### 2.3 Exposition réseau et transport

**F1 — pgadmin.** `docker-compose.yml.tmpl:248-263` : `ports: ["5050:80"]`,
`PGADMIN_CONFIG_MASTER_PASSWORD_REQUIRED: "False"`, lecture de
`PGPASSWORD_SUPERUSER`.

**F2 — Services de cluster.** `docker-compose.yml.tmpl:76` (etcd),
`:123` (PostgreSQL, Patroni), `:141` (`ALLOW_NOSSL`) ; pare-feu ouvert à toute
source par les deux installeurs.

**S3 — Pas de TLS (hors campagne).** `spike/node` et `spike/relay` n'embarquent
aucune pile TLS ; `SESSION_COOKIE_SECURE` et `CSRF_COOKIE_SECURE` sont à
`False` par défaut (`config/settings.py:196-197`).

**S5 — `runserver` en service (relevé pendant S1).** Le backend du portail
démarre avec `manage.py runserver 0.0.0.0:8000` (`Dockerfile`,
`docker-compose.yml:117`), le serveur de développement de Django, non prévu
pour la production (performances, robustesse), et le port 8000 est publié sur
toutes les interfaces : les nœuds PME l'utilisent directement
(`ACCES-INTERFACES.md`). À traiter au lot 4 avec le TLS : serveur WSGI/ASGI
(gunicorn ou uvicorn) derrière le proxy TLS, API jointe par ce seul proxy.

**S4 — Registre HTTP (hors campagne).** `install-linux.sh.tmpl:101-111`
déclare le registre en `insecure-registries`. Atténuation existante : les
images sont épinglées par digest.

**REG-01 — Registre sans authentification (hors campagne, 2026-12-02).**
`docker-compose.yml` : `registry:2` sans authentification, `"5000:5000"`,
`REGISTRY_STORAGE_DELETE_ENABLED: "true"`. L'épinglage par digest empêche de
substituer une image à une PME, pas de lire celles des éditeurs tiers, de les
supprimer (plus aucune installation possible) ni de remplir le disque.

**ED-01 — Services internes de l'éditeur sur le réseau (hors campagne,
2026-12-02).** `docker-compose.yml` publiait etcd (2379, 2380), PostgreSQL
(5432, 5433, 5434), Patroni (8008, 8009), Grafana (3000) et Prometheus (9090)
sur toutes les interfaces. F2 avait traité la pile des PME, pas celle de
l'éditeur, qui contient les comptes, les licences et les jetons.

### 2.4 Confinement de l'application hébergée

**D-05 — Manifeste.** `tenants/manifeste.py:33` : `_CHEMIN` accepte tout
chemin absolu sauf `/` ; les valeurs de `base_de_donnees.variables` ne sont pas
contrôlées (schéma d'URL libre).

**F4 — Root.** `ss-node`, `amane-application`, `amane-etcd`,
`amane-postgresql` tournent en uid 0 ; pas de `cap_drop`, pas de
`no-new-privileges`.

### 2.5 Portail côté serveur

**D-06 — Registre.** `applications/registre.py:44-53` : `urlopen` suit les
redirections ; tout `HTTPError` non-404 rend `False` (→ 409 « image absente »)
au lieu de `RegistreInjoignable` (→ 503).

### 2.6 Cryptographie et intégrité

**C-02 — Petit ordre X25519.** `spike/crates/ss-crypto/src/device_key.rs:47,120` :
`diffie_hellman` sans contrôle `was_contributory()`.

**C-05 — Journal.** `spike/crates/ss-journal/src/journal.rs` :
`count_frames` (l. 163) s'arrête sans erreur sur une trame qui dépasse le
fichier ; `read_range` (l. 113) alloue `vec![0u8; len]` sans borne, puis
s'arrête sans erreur sur `UnexpectedEof` (l. 116).

**CI-01 — Socle Rust hors CI.** Aucun des six workflows de
`.github/workflows/` n'exécute `cargo test` : `ss-crypto`, `ss-journal`,
`ss-consensus`, le nœud et le relais ne sont vérifiés que manuellement. La
campagne a versionné des tests qui échouent (`tests_c01::c02`, `c05`, `c06`
dans `spike/crates/`), donc `cargo test` sur le workspace `spike/` est
actuellement rouge, sans qu'aucune alerte ne le signale.

**C-06 — Époque.** `JournalError` (`error.rs`) n'a pas de variante
`EpochRegression` ; `append` n'impose aucun ordre sur `epoch`.

### 2.7 Disponibilité

**N-01 — Split-brain.** `spike/crates/ss-consensus/src/quorum.rs:67,111` :
`evaluer_quorum` vérifie qu'**au moins** un leader existe, jamais qu'il est
**unique**. Le fencing par timeline (N-02, tenu) limite l'impact.

---

## 3. Procédure de correction

### 3.0 Règles communes à chaque correctif

1. **Prouver l'échec avant** : lancer le test de la campagne (ou en écrire un)
   et conserver la sortie qui échoue.
2. **Corriger au plus petit périmètre**, sans réimplémenter de primitive
   cryptographique (règle 1 de `CLAUDE.md`) ni toucher au proto sans nécessité
   (règle 3).
3. **Prouver le succès après** : même test, plus la suite existante du
   composant (non-régression).
4. **Mettre à jour** : la section 4 de ce document (bilan), la ligne du test
   dans `docs/tests/REGISTRE.md` (résultat, preuve, date), et le tableau de
   bord ci-dessus.
5. **Commit** en français, préfixe `fix(securite)` ou `fix(<composant>)`, un
   commit par test corrigé. Le push se fait sur demande.

**Environnement de test.**

- Django : `python tools/run_d_tests.py [D01 …]` (SQLite jetable via
  `tools/dtests/settings_test.py`) et `python manage.py test <app>` avec un
  module de réglages SQLite. Le conteneur backend n'a pas le code monté : tester
  avec le venv local. Vérifier au premier passage que le chemin SQLite de
  `settings_test.py` (`/tmp/opencode/…`) existe sous Windows.
- Concurrence (D-03) : PostgreSQL 17 jetable, `AMANE_DTESTS_PG=1 python
  tools/run_d_tests.py D03` (voir `tools/dtests/settings_test_pg.py`) ; la
  suite complète se lance aussi avec
  `DJANGO_SETTINGS_MODULE=dtests.settings_test_pg`.
- Rust : pas de toolchain locale ; `docker run rust:1.88-bookworm` avec volumes
  de cache Cargo, depuis `spike/`.
- Pile : `ha-lab/chaos.sh` et le banc de VM pour les tests réseau.

---

### Lot 1 — Portail Django

Ordre : D-01 → D-02 → D-03 → S1 → D-06 → D-05.

#### 1.1 D-01 — Usurpation d'installation

1. **Avant** : `python tools/run_d_tests.py D01` → échec attendu (200, machine
   A modifiée).
2. Dans `devices/api_register.py`, juste après `get_or_create` :
   si `not created and device.tenant_id != tenant.id`, renvoyer **403**
   `{'status': 'refused', 'reason': 'installation_refusee'}` **sans** rien
   modifier, et journaliser un avertissement (tenant du jeton,
   `installation_id`, IP source). Le message ne doit pas révéler que
   l'installation appartient à un autre tenant.
3. Vérifier que la rétrogradation des primaires (l. 231-237) est bien filtrée
   par `tenant=tenant` (c'est le cas) et n'est atteinte qu'après le contrôle.
4. Ajouter un test unitaire dans `devices/tests.py` (refus + machine A
   inchangée + cas nominal : même tenant, mise à jour acceptée).
5. **Après** : `run_d_tests.py D01` vert ; `python manage.py test devices`.

**Critère d'acceptation** : 403, aucune colonne de la machine A modifiée,
heartbeat légitime inchangé.

#### 1.2 D-02 — Licence expirée

1. **Avant** : `run_d_tests.py D02` → 201 au lieu de 403.
2. Dans `api_register.py:145`, filtrer
   `Q(expires_at__isnull=True) | Q(expires_at__gte=timezone.localdate())`.
   Si une licence active existe mais toutes sont expirées : 403
   `reason: 'license_expired'` ; si aucune n'est active : 403 `no_license`
   (inchangé, prioritaire).
3. Décider du sort des **machines déjà enregistrées** à l'expiration : refus
   au prochain heartbeat (comportement obtenu par ce correctif). À confirmer :
   un délai de grâce est-il voulu ? (voir points à arbitrer).
4. Chercher les autres lectures de « licence active » (`grep -rn
   "is_active=True" licenses tenants devices`) et factoriser un
   `License.objects.valides()` si plusieurs endroits sont concernés.
5. **Après** : `run_d_tests.py D02` vert ; `manage.py test devices licenses`.

#### 1.3 D-03 — Sièges concurrents

1. **Avant** : `run_d_tests.py D03` → itérations déviantes.
2. Envelopper le traitement (de la lecture de la licence au contrôle des
   sièges) dans `transaction.atomic()` et verrouiller la ligne du tenant :
   `Tenant.objects.select_for_update().get(pk=tenant.pk)` avant
   `get_or_create`. Les enregistrements d'un même tenant sont ainsi
   sérialisés ; ceux de tenants différents restent parallèles.
3. Compter les sièges **avant** de créer la machine : si le quota est atteint,
   refuser sans créer de ligne (supprime le `is_active=False` a posteriori).
4. **Après** : `run_d_tests.py D03` vert sous SQLite, puis **rejouer sur
   PostgreSQL** (stack compose : `DJANGO_SETTINGS_MODULE=config.settings`,
   le test en `TransactionTestCase`) — SQLite ignore `select_for_update`.

**Critère** : sur 15 itérations, exactement 1×201 + 1×403 et 1 siège actif,
sous SQLite et sous PostgreSQL.

#### 1.4 S1 — Limite de tentatives

1. **Avant** : écrire un test : 20 `POST /api/auth/login/` invalides → aucun
   429.
2. Dans `config/settings.py` (`REST_FRAMEWORK`) : ajouter
   `ScopedRateThrottle` et des taux par portée, par exemple `login: 10/min`,
   `inscription: 5/h`, `jeton_pme: 60/min`. Poser `throttle_scope` sur
   `login_view`, `register_view` et les quatre vues `AllowAny` à jeton.
3. Le throttling DRF s'appuie sur le cache : le cache local par défaut est
   propre à chaque processus. Si le backend tourne avec plusieurs workers,
   configurer un cache partagé (base de données ou Redis) — à vérifier dans le
   `Dockerfile` du backend.
4. Vérifier que l'IP vue est la bonne derrière un proxy, sinon tous les
   clients partagent le même compteur — et qu'un `X-Forwarded-For` forgé ne
   permet pas de choisir son IP (les nœuds joignent Django en direct sur
   :8000).
5. **Après** : le test reçoit 429 au-delà du seuil ; un heartbeat normal (une
   annonce toutes les N secondes par machine) reste sous le seuil.

#### 1.5 D-06 — Registre

1. **Avant** : `run_d_tests.py D06` → 3 échecs.
2. Dans `applications/registre.py` :
   - construire un `opener` avec un `HTTPRedirectHandler` qui **refuse** toute
     redirection (lève une erreur) ; le HEAD d'un manifeste par digest n'a pas
     de raison légitime d'être redirigé vers une autre machine. Si un registre
     réel en a besoin (stockage S3), n'autoriser que le même hôte ;
   - 404 → `False` ; 2xx → `True` ; **401, 403, 5xx et redirection refusée →
     `RegistreInjoignable`** (renommer éventuellement en `RegistreIndisponible`
     avec le code dans le message).
3. La vue `applications/views.py:44` rend déjà 503 sur `RegistreInjoignable` :
   rien à changer.
4. **Après** : `run_d_tests.py D06` vert ; `manage.py test applications`.

#### 1.6 D-05 — Manifeste

1. **Avant** : `run_d_tests.py D05` → 6 manifestes acceptés.
2. Dans `tenants/manifeste.py` :
   - **volumes** : refuser les chemins système par préfixe : `/bin`, `/boot`,
     `/dev`, `/etc`, `/lib`, `/lib64`, `/proc`, `/root`, `/run`, `/sbin`,
     `/sys`, `/usr`, `/var/run`, `/var/lib/docker`, ainsi que tout segment
     `..` ;
   - **`base_de_donnees.variables`** : si la valeur contient `://`, le schéma
     doit être `postgres` ou `postgresql` ;
   - **commande / hooks** : voir point à arbitrer D-05c ; en l'absence de
     décision, ne rien filtrer (l'image appartient de toute façon à l'éditeur
     tiers, et le réseau est `internal`).
3. Ajouter un test de **non-régression du gabarit** : le compose généré ne
   contient aucun montage dont la source commence par `/` ou `.` pour le
   service `amane-application` (verrouille la protection qui rend D-05
   non critique).
4. Vérifier que les manifestes existants du banc (`ha-lab/`, micro-SaaS
   listmonk, app-egress, app-multi, app-migrations) passent toujours.
5. **Après** : `run_d_tests.py D05` vert (ou partiellement, selon D-05c),
   `manage.py test tenants applications`.

---

### Lot 2 — Pile PME générée

Les correctifs portent sur `templates/tenants/` et les installeurs. Chaque
correctif se vérifie en générant un compose
(`GET /api/tenants/me/download/compose/`), puis sur le banc.

#### 2.1 F1 — pgadmin

1. **Avant** : compose généré → `5050:80`, `MASTER_PASSWORD_REQUIRED: "False"`.
2. **Recommandé** : retirer pgadmin de la pile par défaut et le placer derrière
   un profil Compose `outils` (`profiles: ["outils"]`), lancé seulement à la
   demande ; dans ce profil, publier sur `127.0.0.1:5050` uniquement et mettre
   `PGADMIN_CONFIG_MASTER_PASSWORD_REQUIRED: "True"`.
3. Retirer 5050 des règles de pare-feu des deux installeurs et l'affichage du
   mot de passe pgadmin en fin d'installation (`install-linux.sh.tmpl:220-223`,
   équivalent Windows).
4. Mettre à jour `ACCES-INTERFACES.md` (accès via tunnel SSH ou console locale).
5. **Après** : sur le banc, `ss -tlnp | grep 5050` vide (ou lié à 127.0.0.1
   avec le profil) ; depuis un autre poste, `curl http://<serveur>:5050` →
   refusé.

#### 2.2 F2 — Services de cluster

1. **Avant** : `ss -tlnp` → 2379, 2380, 5432, 8008 sur `0.0.0.0`.
2. **Liaison** : publier sur l'IP du nœud :
   `"${NODE_IP}:2379:2379"`, etc. (serveur et témoin). Vérifier que `NODE_IP`
   est toujours défini dans le `.env` produit par les installeurs.
3. **Pare-feu** : dans les installeurs, restreindre la source aux machines du
   cluster (IP renvoyées par `cluster-status`) ou, à défaut, au sous-réseau
   local ; prévoir la mise à jour de la règle à l'ajout d'une machine
   (l'installeur de la nouvelle machine ne peut pas modifier les autres : à
   défaut, sous-réseau local).
4. **Authentification et chiffrement** (etcd TLS client/pair, SSL PostgreSQL
   à la place de `ALLOW_NOSSL`, authentification de l'API REST Patroni) :
   reporté au **lot 4**, avec la décision maillage WireGuard ou TLS natif.
5. **Après** : `ss -tlnp` → liaisons sur `NODE_IP` ; `bash ha-lab/chaos.sh`
   vert (bascule toujours fonctionnelle) ; depuis un poste hors cluster,
   `etcdctl --endpoints <serveur>:2379 get / --prefix` → refusé.

**Risque** : si l'IP du nœud change (DHCP), les liaisons tombent. L'installeur
doit exiger ou recommander une IP fixe.

#### 2.3 F3 — Jetons hors de l'environnement

> **Requalifié le 2026-12-01** (voir le journal) : `docker inspect` exige
> l'accès à Docker, équivalent à root. Les vraies fuites vers des comptes
> ordinaires sont les **droits des fichiers** et l'**argument de ligne de
> commande** ; la procédure ci-dessous (fichiers `*_FILE` lus par `ss-node`)
> n'a pas été suivie.

1. **Avant** : `docker inspect ss-node` montre les deux jetons.
2. Côté `ss-node` (Rust) : accepter `RELAY_AUTH_TOKEN_FILE` et
   `REGISTRATION_TOKEN_FILE` (lecture du fichier, priorité sur la variable),
   en gardant la variable en repli pour les piles déjà déployées.
3. Côté pile : l'installeur écrit les deux jetons dans le volume `secrets`
   (droits 600) ; le gabarit ne contient plus que les chemins.
4. **Après** : `docker inspect ss-node` ne montre plus de jeton ; le nœud
   s'annonce et dépose ses sauvegardes normalement.

#### 2.4 S2 — Jeton d'enregistrement

1. **En-tête plutôt qu'URL** : les quatre vues à jeton acceptent
   `Authorization: Bearer <jeton>` ; le paramètre `?token=` reste accepté
   pendant une période de transition, avec un avertissement journalisé. Les
   installeurs passent à l'en-tête.
2. **Rotation** : action « Régénérer le jeton » dans la console éditeur. Les
   machines installées utilisent ce jeton pour leur annonce : prévoir un
   recouvrement (ancien jeton accepté N jours) ou la redistribution par
   l'annonce elle-même.
3. **Jeton du relais** : dérivé de `amane-relais/v1/<tenant>` ; sa rotation
   demande un compteur de version dans la dérivation (`v2`), côté `ss-crypto`
   et `tenants/relais.py`. À traiter séparément.
4. **Après** : test : un jeton régénéré refuse l'ancien après la période de
   recouvrement ; les journaux d'accès ne contiennent plus de jeton.

#### 2.5 F4 — Moindre privilège

1. **Avant** : `docker exec <c> id` → uid 0 pour quatre conteneurs.
2. `ss-node` : `USER` non root dans `spike/node/Dockerfile` ; `amane-init`
   prépare les droits des volumes (il le fait déjà pour d'autres services).
3. `amane-application` : `cap_drop: [ALL]` et
   `security_opt: ["no-new-privileges:true"]`. L'uid de l'application dépend
   de l'image de l'éditeur tiers : voir points à arbitrer.
4. etcd : `user:` non root avec volume aux bons droits ; PostgreSQL (Spilo) :
   démarre en root puis abaisse lui-même ses droits — le laisser, ajouter
   `no-new-privileges`.
5. **Après** : `id` dans chaque conteneur ; `chaos.sh` vert ; les quatre
   micro-SaaS du banc démarrent.

---

### Lot 3 — Socle Rust

Compilation et tests via Docker (`rust:1.88-bookworm`), depuis `spike/`.

#### 3.1 C-02 — Points de petit ordre X25519

1. **Avant** : `cargo test -p ss-crypto tests_c01::c02` → échec.
2. Dans `device_key.rs`, après chaque `diffie_hellman` (l. 47 et l. 120) :
   `if !shared.was_contributory() { return Err(CryptoError::InvalidPublicKey) }`.
   La fonction est fournie par `x25519-dalek` (aucune primitive écrite à la
   main). `InvalidPublicKey` existe déjà dans `CryptoError`.
3. Vérifier l'enrôlement (`ss-node enroler`) : la clé publique reçue passe par
   `seal_dek`, elle sera donc refusée en amont.
4. **Après** : `c02` vert ; `cargo test -p ss-crypto -p ss-journal
   -p ss-consensus` ; `cd ../core-rust && cargo test -p ss-client`.

#### 3.2 C-05 — Journal : trames tronquées et longueur hostile

1. **Avant** : `cargo test -p ss-journal tests_c01::c05` → échec.
2. Introduire `TAILLE_MAX_TRAME` (à fixer d'après la plus grosse entrée
   réelle, par exemple 16 Mio) : toute longueur supérieure →
   `JournalError::Corrupted`, **avant** l'allocation.
3. Dans `read_range`, `UnexpectedEof` au milieu d'une trame →
   `Corrupted { index }` au lieu de `break`.
4. Dans `count_frames`, une trame qui dépasse le fichier → erreur au lieu de
   `break`. Une trame tronquée **en fin de fichier** est le résultat normal
   d'un arrêt brutal : fournir une réparation explicite
   (`Journal::reparer()`, qui tronque le fichier à la dernière trame complète
   et le journalise), appelée par `ss-node` au démarrage. Voir points à
   arbitrer C-05.
5. **Après** : `c05` vert ; tests existants de `ss-journal`, `node`,
   `ss-client`.

#### 3.3 C-06 — Régression d'époque

1. **Avant** : test `c06` (actuellement noté BLOQUE, il panique).
2. Ajouter `JournalError::EpochRegression { derniere: u64, recue: u64 }`.
3. `Journal` mémorise l'époque de la dernière entrée (lue à l'ouverture en
   déchiffrant la dernière trame) ; `append` refuse `epoch < derniere`.
4. Réécrire `c06` pour asserter la nouvelle erreur ; chercher les `match` sur
   `JournalError` dans `spike/node` et `core-rust` (exhaustivité).
5. **Après** : `c06` vert ; registre : BLOQUE → PASS.

#### 3.4 N-01 — Détection du split-brain

1. **Avant** : harnais N-01 → `SousLeSeuil`.
2. Ajouter `Motif::SplitBrain` (et son `Display`) dans `quorum.rs`.
3. Dans `evaluer_quorum`, compter les leaders en flux : plus d'un →
   `Perdu(Motif::SplitBrain)`, testé **avant** le contrôle du standby.
4. Test unitaire dans `quorum.rs` (deux leaders → `Perdu(SplitBrain)`, code
   `perdu`) ; vérifier dans `spike/node/src/cmd/run.rs` que `Perdu` interdit
   bien l'écriture (déjà couvert par `quorum_perdu_interdit_l_ecriture`).
5. **Après** : tests `ss-consensus` et `node` ; registre N-01 → PASS.

#### 3.5 CI-01 — Tests Rust en CI (fait le 2026-12-01, `build-rust.yml`)

1. Ajouter un workflow `.github/workflows/build-rust.yml` : `cargo test` sur
   les workspaces `spike/` et `core-rust/` (image `rust:1.88`, cache Cargo),
   plus `cargo clippy -- -D warnings` si le code le permet.
2. Le placer **après** C-02, C-05, C-06 et N-01 : il doit démarrer vert.
3. **Après** : workflow vert sur `main3` ; un test volontairement cassé le fait
   échouer.

#### 3.6 R-01 — 401 ou 403

Pas de correctif de code recommandé (voir points à arbitrer). Si la décision
est de produire 403, il faut que la requête indique le tenant du jeton, sans
quoi le relais ne peut pas distinguer « jeton faux » de « jeton d'un autre
tenant ».

---

### Lot 4 — Transport (TLS)

Lot d'architecture : il commence par une décision (points à arbitrer S3).
**Il s'ouvre par le maillage WireGuard du cluster** (décision F2b du
2026-12-01) : etcd, PostgreSQL et Patroni publiés sur l'interface WireGuard
seulement, ce qui ferme aussi l'exposition au réseau local sous Linux, où le
pare-feu ne filtre pas les ports publiés par Docker.

1. **Portail éditeur** : reverse proxy TLS (Caddy ou Traefik) avec certificat
   public ; backend servi par gunicorn (ou uvicorn) au lieu de `runserver`,
   port 8000 non publié, API jointe par ce seul proxy (S5) — avec plusieurs
   workers, passer le cache des limites S1 sur un cache partagé ; `SESSION_COOKIE_SECURE`, `CSRF_COOKIE_SECURE`, HSTS à `True` en
   production ; `SECURE_PROXY_SSL_HEADER` est déjà en place.
2. **Relais** (`relay-deploy/`) : même reverse proxy TLS.
3. **Console `ss-node`** sur le LAN : certificat auto-signé généré au premier
   démarrage (bibliothèque `rustls` / `rcgen`, pas de code maison), empreinte
   affichée par l'installeur.
4. **Registre** (S4) : TLS sur le registre, retrait de `insecure-registries`
   des installeurs.
5. **Cluster** (suite de F2) : TLS etcd, SSL PostgreSQL, authentification
   Patroni — ou activation du maillage WireGuard déjà présent dans
   `orchestrator-go/mesh`.

**Après** : capture réseau sur le banc : aucun mot de passe, cookie ou jeton
en clair.

---

### Lot 5 — Re-tests et campagne de contrôle

1. Rejouer **N-03** (corrigé par `00066a6`) et **N-04**, mettre à jour le
   registre.
2. Rejouer l'audit **A-05** sur le banc de VM après les lots 2 et 4.
3. **L-12** : déployer un serveur du banc avec LUKS (`CHIFFREMENT_DISQUE=oui`),
   mesurer, et vérifier que la remontée `chiffrement_disque` s'affiche au
   portail.
4. Mettre à jour `docs/refonte-v3/AMANE-Refonte-V3.md` (synthèse sécurité) et
   régénérer le PDF.

---

## 4. Journal des correctifs

Une entrée par correctif, ajoutée au moment où il est prouvé.

<!-- Modèle d'entrée
### AAAA-MM-JJ — <ID> — <titre>

- **Statut** : 🟢 Corrigé
- **Fichiers** : …
- **Correctif** : …
- **Preuve avant** : commande + résultat (échec)
- **Preuve après** : commande + résultat (succès), suites de non-régression
- **Effets de bord / limites** : …
- **Commit** : `<sha>` — `<message>`
- **Registre** : ligne mise à jour (oui/non)
-->

### 2026-12-01 — Préalable — harnais de test du groupe D portable

- **Fichiers** : `tools/dtests/settings_test.py`, `tools/run_d_tests.py`
- **Changement** : la base SQLite jetable était codée en dur sous
  `/tmp/opencode` (donc `C:\tmp\opencode` sous Windows). Elle va désormais dans
  le dossier temporaire du système (`tempfile.gettempdir()/amane-d-tests`),
  réglable par `AMANE_DTESTS_DIR`. Aucun changement de comportement des tests.
- **État de départ du lot 1** (`docs/tests/artifacts-securite/lot1-d-avant.txt`) :
  11 tests, 6 échecs — D-01, D-02, D-05, D-06 (×3). D-03 est passé sur cette
  exécution : la course est non déterministe (6 à 9 itérations sur 15
  déviaient pendant la campagne) ; il reste à corriger.

### 2026-12-01 — D-01 — Usurpation d'installation

- **Statut** : 🟢 Corrigé
- **Fichiers** : `devices/api_register.py`, `devices/tests.py`
- **Correctif** : juste après `get_or_create`, si la machine existait déjà et
  appartient à un autre tenant que celui du jeton, la requête est refusée en
  **403** `reason: installation_refusee`, **avant** toute mise à jour (nom
  d'hôte, adresses, rôle, rétrogradation des primaires). Le message est neutre
  (il ne révèle pas que l'installation existe chez un autre client) ; la
  tentative est journalisée en avertissement (installation, tenant du jeton,
  IP source).
- **Preuve avant** : `python tools/run_d_tests.py D01` → `FAIL` : 200
  `authorized`, machine A modifiée (`machine-a` → `machine-pirate`,
  `192.168.1.10:9001` → `10.0.0.9:9001`)
  (`docs/tests/artifacts-securite/lot1-d-avant.txt`).
- **Preuve après** : `python tools/run_d_tests.py D01` → `OK`, 403 et
  avertissement journalisé (`docs/tests/artifacts-securite/d01-apres.txt`).
- **Tests ajoutés** : `devices/tests.py` (`UsurpationInstallationTests`) —
  refus sans aucune modification (tenant, nom, adresse, rôle ; aucune machine
  créée chez B ; motif neutre) et cas nominal (le bon tenant met bien sa
  machine à jour). `manage.py test devices` → 2 tests OK.
- **Non-régression** : `manage.py test` (toutes les applications, SQLite) →
  **138 tests OK** ; suite D → 5 échecs restants, tous déjà connus (D-02, D-05,
  D-06 ×3), aucun nouveau.
- **Effets de bord / limites** : une machine réellement transférée d'un client
  à un autre doit désormais être supprimée côté portail (ou réinstallée avec un
  nouvel `installation_id`) avant de s'annoncer chez le nouveau client. Le
  correctif ne protège pas l'`installation_id` lui-même : il reste un
  identifiant, pas un secret (l'authentification de la machine reste celle du
  jeton du tenant, cf. S2).
- **Commit** : `3baef99` — `fix(securite): D-01 — refuser l'annonce d'une installation d'un autre tenant` (poussé sur `main3`).
- **Registre** : `docs/tests/REGISTRE.md`, ligne D-01 → PASS.

### 2026-12-01 — D-02 — Licence expirée

- **Statut** : 🟢 Corrigé
- **Fichiers** : `devices/api_register.py`, `devices/tests.py`
- **Correctif** : l'annonce cherche d'abord une licence active (`is_active`) ;
  aucune → 403 `no_license` (inchangé, prioritaire). Parmi les actives, seule
  compte une licence **non expirée** : `expires_at` vide ou postérieur ou égal
  à la date du jour (`expires_at` est le dernier jour valide). Si toutes les
  licences actives sont expirées → **403 `license_expired`**, avant toute
  création ou mise à jour de machine.
- **Preuve avant** : `python tools/run_d_tests.py D02` →
  `test_licence_expiree_refusee` en échec : 201 au lieu de 403
  (`docs/tests/artifacts-securite/lot1-d-avant.txt`).
- **Preuve après** : `python tools/run_d_tests.py D02` → 2 tests OK
  (`docs/tests/artifacts-securite/d02-apres.txt`).
- **Tests ajoutés** : `devices/tests.py` (`LicenceExpireeTests`, 5 tests) —
  expirée la veille → 403 `license_expired` sans machine créée ; expirant le
  jour même → acceptée ; sans date → acceptée ; inactive → `no_license`
  prioritaire ; une licence expirée plus récente ne masque pas une licence
  renouvelée encore valide.
- **Non-régression** : `manage.py test` → **143 tests OK** ; suite D →
  4 échecs restants, tous connus (D-05, D-06 ×3).
- **Effets de bord / limites** :
  - **Les clusters déjà installés ne s'arrêtent pas.** Le nœud (`ss-node`,
    `annoncer_au_saas`) absorbe le refus de son battement de cœur, et
    l'orchestrateur ne le remonte qu'à l'amorçage. Une licence expirée bloque
    donc les **nouvelles** installations et fige l'état remonté au portail,
    mais la PME garde l'accès à ses données (point à arbitrer D-02c).
  - Refus immédiat, sans délai de grâce : recommandation D-02b appliquée par
    défaut, à confirmer.
  - L'expiration n'est encore affichée nulle part : `Tenant.licence_status`
    (tableau de bord, vue des clusters) ne regarde que les sièges. À traiter
    avec D-02c.
- **Commit** : `fa273f1` — `fix(securite): D-02 — refuser l'annonce sur une licence expirée` (poussé sur `main3`).
- **Registre** : `docs/tests/REGISTRE.md`, ligne D-02 → PASS.

### 2026-12-01 — D-03 — Sièges concurrents

- **Statut** : 🟢 Corrigé
- **Fichiers** : `devices/api_register.py`, `devices/tests.py`,
  `tools/dtests/settings_test.py`, `tools/dtests/settings_test_pg.py` (nouveau),
  `tools/run_d_tests.py`
- **Correctif** :
  - la vue d'annonce s'exécute dans une transaction (`transaction.atomic`) et
    verrouille la ligne du tenant (`select_for_update`) : les annonces d'un
    même tenant sont sérialisées, celles de tenants différents restent
    parallèles ;
  - pour une **nouvelle** machine (hors témoin), les sièges sont comptés
    **avant** sa création : quota atteint → 403 `licence_exceeded`, **aucune
    ligne créée**. Avant, la machine était créée puis désactivée ;
  - machine déjà connue : le contrôle après mise à jour reste (cas d'une
    licence réduite), sans la désactiver ;
  - `seats_used` du refus donne désormais le nombre réel de sièges occupés
    (le message affichait `seats/seats`).
- **Preuve avant** : sous SQLite (Windows), la course **ne se reproduisait
  pas** (5/5 exécutions vertes, SQLite sérialise les écritures). Sous
  **PostgreSQL 17** (base de production) : 3 exécutions, **3 échecs** — 3, 1
  et 1 itérations sur 15 en `[403, 403]` avec **0 siège actif** : une licence
  à 1 siège rejetait la seule machine légitime
  (`docs/tests/artifacts-securite/d03-avant-postgresql.txt`).
- **Preuve après** : D-03 **5/5 vert sous PostgreSQL et 5/5 sous SQLite**
  (`docs/tests/artifacts-securite/d03-apres.txt`).
- **Tests ajoutés** : `devices/tests.py` (`SiegesTests`, 5 tests) — machine en
  trop refusée sans être enregistrée (`seats_used` = 1/1) ; machine connue
  acceptée quota plein ; témoin hors quota ; machine refusée acceptée dès qu'un
  siège se libère ; licence réduite → machines en surnombre refusées (2/1).
- **Non-régression** : `manage.py test` → **148 tests OK sous SQLite et sous
  PostgreSQL** ; suite D → 4 échecs restants, tous connus (D-05, D-06 ×3), sur
  les deux bases.
- **Harnais** :
  - nouveau réglage `tools/dtests/settings_test_pg.py` (PostgreSQL jetable
    `127.0.0.1:55432`), activé par `AMANE_DTESTS_PG=1` ;
  - la base SQLite de test passe en `transaction_mode: IMMEDIATE` : avec la
    transaction, deux annonces simultanées se bloquaient mutuellement et SQLite
    en rejetait aussitôt une (« database is locked ») au lieu d'attendre. Ne
    concerne pas PostgreSQL.
  - les preuves déjà versionnées (`d01-apres.txt`, `d02-apres.txt`,
    `lot1-d-avant.txt`) sont réencodées en UTF-8 (elles étaient en cp1252,
    sortie console Windows).
- **Effets de bord / limites** :
  - une machine refusée faute de siège n'apparaît plus dans le parc (elle
    n'est plus enregistrée) ; elle sera acceptée automatiquement à sa
    prochaine annonce si un siège s'est libéré. Avant, elle restait
    enregistrée **désactivée**, donc refusée en `device_disabled` **même après
    libération d'un siège** — défaut corrigé au passage ;
  - les machines refusées **avant** ce correctif restent en base, désactivées :
    l'administrateur doit les supprimer ou les réactiver ;
  - si le portail tournait un jour sur SQLite avec plusieurs workers, il
    faudrait aussi `transaction_mode: IMMEDIATE` dans `config/settings.py`
    (la production est sur PostgreSQL).
- **Commit** : `022077e` — `fix(securite): D-03 — contrôle des sièges atomique à l'annonce`, poussé avec la fusion `cb03381`.
- **Registre** : `docs/tests/REGISTRE.md`, ligne D-03 → PASS.

### 2026-12-01 — N-01 — Split-brain (corrigé par l'équipe)

- **Statut** : 🟢 Corrigé, hors de ce suivi : commit `b8e0f2a`
  (`fix(consensus): détecter le split-brain dans la garde de quorum (N-01)`),
  arrivé sur `main3` pendant le lot 1 et fusionné dans `cb03381`.
- **Fichiers** : `spike/crates/ss-consensus/src/quorum.rs`,
  `spike/node/src/cmd/run.rs`
- **Correctif** (relu) : conforme à la procédure 3.4 — `Motif::SplitBrain`
  ajouté ; `evaluer_quorum` compte les primaires **en service** : 0 →
  `Perdu(AucunPrimaire)`, plus d'un → `Perdu(SplitBrain)`, testé **avant** le
  standby synchrone ; un ancien leader arrêté n'est pas compté (pas de fausse
  alerte pendant une bascule). Côté nœud, `decider()` interdit l'écriture.
- **Preuve après** : `docs/tests/artifacts-n01/n01-split-brain-cargo-test.txt`
  (`ss-consensus` : 10 tests OK, dont `deux_primaires_signifient_split_brain`
  et `un_ancien_leader_arrete_n_est_pas_un_split_brain`).
- **Vérification de ce suivi** : code et tests relus ; non rejoué localement
  (pas de toolchain Rust sur ce poste) — il le sera avec le lot 3 et la CI
  Rust (CI-01).
- **Registre** : N-01 → PASS (mis à jour par l'équipe).

### 2026-12-01 — S1 — Limite de tentatives

- **Statut** : 🟢 Corrigé
- **Fichiers** : `api/limites.py` (nouveau), `api/auth.py`, `config/settings.py`,
  `devices/api_register.py`, `devices/api_cluster_status.py`,
  `tenants/api_pme.py`, `dashboard/api_images.py`, `api/tests.py`
- **Correctif** :
  - **par adresse IP** (throttling DRF, taux dans
    `REST_FRAMEWORK['DEFAULT_THROTTLE_RATES']`) :

    | Portée | Routes | Taux |
    |---|---|---|
    | `connexion` | `POST /api/auth/login/` | 10/min |
    | `inscription` | `POST /api/auth/register/` | 5/h |
    | `jeton_pme` | `POST /api/devices/register/`, `GET /api/devices/cluster-status/` | 120/min |
    | `telechargement_pme` | `GET /api/tenants/pme/compose/`, `GET /api/node-image/telecharger/` | 30/h |

    120/min laisse passer une PME entière derrière une seule adresse (le nœud
    s'annonce au plus toutes les 10 s, 60 s par défaut) ;
  - **par compte**, à la connexion : 10 **échecs** en 15 min → 429 pour ce nom,
    quelle que soit l'IP (attaque répartie). Seuls les échecs comptent ; une
    connexion réussie remet le compteur à zéro. Le compteur porte sur le nom
    saisi, existant ou non : pas d'énumération des comptes. Le nom n'entre
    dans le cache que sous forme d'empreinte SHA-256 ;
  - **IP du client** : `X-Forwarded-For` n'est lu que si la connexion vient
    d'un proxy de confiance (`PROXYS_DE_CONFIANCE`, par défaut
    `172.16.0.0/12`, le réseau Docker où vit le nginx de la console), et
    seulement sa **dernière** entrée, celle ajoutée par ce proxy. Ailleurs —
    les nœuds PME joignent Django en direct sur :8000 — c'est l'adresse de la
    connexion qui compte. Le réglage DRF `NUM_PROXIES` a été écarté : à 1, un
    client direct sur :8000 choisissait son IP en forgeant l'en-tête ; à 0,
    tous les utilisateurs de la console partageaient l'IP de nginx ;
  - **message en français** pour les refus 429 (`Trop de tentatives.
    Réessayez dans N s.`), avec `Retry-After` : la console affiche `detail`
    tel quel (gestionnaire `api.limites.gestionnaire_exceptions`).
- **Preuve avant** : sur le code d'origine, 7 des 8 tests de la première
  version échouent (aucune limite : 200 ou 400 au lieu de 429) ; seul « une
  connexion réussie remet le compteur à zéro » passe, trivialement
  (`docs/tests/artifacts-securite/s1-avant.txt`).
- **Preuve après** : `api.tests.LimitesDeTentativesTests` → **9 tests OK**
  (`docs/tests/artifacts-securite/s1-apres.txt`) : limite par IP à la
  connexion (et message français), compte bloqué après 10 échecs depuis
  10 IP, nom inexistant traité pareil, remise à zéro après succès,
  `X-Forwarded-For` forgé ignoré en direct, un compteur par client derrière
  nginx, inscription, routes à jeton, téléchargements.
- **Non-régression** : `manage.py test` → **157 tests OK** sous SQLite (ordre
  normal et `--reverse`) et sous PostgreSQL ; suite D → 4 échecs connus ;
  D-03 toujours vert sous PostgreSQL (30 annonces par exécution, sous la
  limite).
- **Tests existants adaptés** : `api/tests.py` — `cache.clear()` en début de
  test dans `AuthEndpointTests`, `RegisterTests` et
  `NodeImagePmeDownloadTests`. Les compteurs vivent dans le cache et
  survivent d'un test à l'autre : `RegisterTests` fait déjà 5 inscriptions,
  exactement la limite horaire.
- **Effets de bord / limites** :
  - les compteurs sont dans le cache **local du processus** : valable avec le
    `runserver` actuel (un seul processus) ; avec plusieurs workers, il faudra
    un cache partagé (base de données ou Redis), sinon chaque worker a ses
    propres compteurs ;
  - blocage par compte : un attaquant peut empêcher un utilisateur précis de
    se connecter pendant 15 min en échouant 10 fois à sa place. C'est le prix
    de toute protection par compte ; la fenêtre est courte et ne se prolonge
    pas ;
  - si le portail est un jour placé derrière un autre proxy que le nginx du
    réseau Docker, il faudra l'ajouter à `PROXYS_DE_CONFIANCE` ;
  - nouveau constat **S5** (backend en `runserver`, :8000 publié) ajouté au
    tableau de bord, à traiter au lot 4.
- **Commit** : `c06eb75` — `fix(securite): S1 — limites de tentatives sur les routes publiques du portail`, poussé avec la fusion `915fdbc`.
- **Registre** : S1 n'a pas de ligne au registre de la campagne (constat hors
  campagne) ; preuves dans `docs/tests/artifacts-securite/`.

### 2026-12-01 — Note — N-03/N-04 : le correctif ne compilait pas

La fusion `915fdbc` a apporté `57c2a1f` (`fix: rétablir la compilation du nœud
(N-03/N-04)`) : le correctif `00066a6` cassait la compilation de `spike/node`.
Rien ne l'a signalé, faute de CI Rust (CI-01). N-03 reste à re-tester au lot 5.

### 2026-12-01 — D-06 — Registre : redirections et codes d'erreur

- **Statut** : 🟢 Corrigé
- **Fichiers** : `applications/registre.py`, `applications/views.py`,
  `applications/tests.py`, `tools/dtests/tests_portail.py`
- **Correctif** :
  - les requêtes au registre passent par un ouvreur urllib qui **ne suit
    aucune redirection** (`_SansRedirection`) : une 3xx remonte en erreur et
    la tentative est journalisée ; le portail n'interroge jamais l'adresse
    choisie par le registre ;
  - `True` sur 2xx, `False` **uniquement** sur 404 ; 401, 403, 5xx,
    redirection et adresse injoignable → `RegistreInjoignable`, avec le motif
    de chaque adresse essayée (par exemple `HTTP 401`, `HTTP 302 (redirection
    refusée)`, `injoignable`) ;
  - la vue de validation rend 503 avec ce motif dans `detail` ; 409 est
    réservé à une image réellement absente.
- **Preuve avant** — **sur de vrais serveurs HTTP locaux**, plus seulement en
  simulant `urlopen` comme la campagne : la redirection 302 a été
  **réellement suivie** (la cible a reçu `HEAD /latest/meta-data/`, pour 301,
  302, 307 et 308) ; 401/403/500/503 → `False` (« image absente ») ;
  validation avec registre 401 → 409 (`docs/tests/artifacts-securite/d06-avant.txt`,
  10 échecs sur les nouveaux tests, 3 sur le harnais de campagne réécrit).
- **Preuve après** : `manage.py test applications` → 19 tests OK ;
  `python tools/run_d_tests.py D06` → 4 tests OK
  (`docs/tests/artifacts-securite/d06-apres.txt`).
- **Tests** :
  - `applications/tests.py` : `serveur_http_local` (vrai serveur sur
    `127.0.0.1`, port libre, enregistre les requêtes reçues),
    `RegistreReelTests` (200/404, 401/403/500/503, 301/302/307/308 jamais
    suivies, registre arrêté) et `ValiderRegistreReelTests` (401 → 503,
    302 → 503, 404 → 409). L'ancienne classe `RegistreTests`, qui simulait
    `urllib.request.urlopen`, est retirée : le module n'appelle plus
    `urlopen`, ses faux n'auraient plus rien intercepté et ses tests auraient
    réussi sans rien prouver ;
  - harnais de campagne `D06RegistreTests` réécrit sur les mêmes serveurs
    locaux, avec **les mêmes noms et les mêmes assertions**. La cible de
    redirection est un serveur local qui joue `169.254.169.254` : l'adresse
    réelle n'est jamais interrogée.
- **Non-régression** : `manage.py test` → **161 tests OK** sous SQLite (ordre
  normal et `--reverse`) et sous PostgreSQL ; suite D → 10/11, seul D-05
  reste, sur les deux bases.
- **Effets de bord / limites** :
  - un registre qui exigerait une authentification (401 + jeton, comme Docker
    Hub) est désormais signalé « indisponible » au lieu d'« image absente » :
    c'est le registre AMANE qui est visé, sans authentification aujourd'hui ;
  - sous Windows, un refus de connexion coûte ~2 s et `localhost` essaie
    d'abord `::1` : en `runserver` sur l'hôte, une validation peut prendre
    quelques secondes quand le premier candidat (`registry:5000`) est
    absent. Comportement antérieur, inchangé.
- **Commit** : `280aa0f` — `fix(securite): D-06 — ne jamais suivre les redirections du registre, 401/403/5xx en 503` (poussé sur `main3`).
- **Registre** : `docs/tests/REGISTRE.md`, ligne D-06 → PASS.

### 2026-12-01 — D-05 — Validateur de manifeste

- **Statut** : 🟢 Corrigé. Volumes et schémas d'URL durcis ; la commande
  n'est pas filtrée, par décision D-05c (validée le 2026-12-01).
- **Fichiers** : `tenants/manifeste.py`, `tenants/tests.py`,
  `tools/dtests/tests_portail.py`
- **Correctif** :
  - **volumes** (`_chemin_volume`) : chemin absolu **normalisé** (refus de
    `//`, `/./`, `/../` et du `/` final) et **hors des emplacements
    réservés**, par préfixe : système de l'image (`/bin`, `/boot`, `/dev`,
    `/etc`, `/lib*`, `/proc`, `/root`, `/run`, `/sbin`, `/sys`, `/usr`,
    `/var/run`, `/var/lib/docker`) **et `/amane`**. Constat fait en écrivant
    le correctif : le conteneur de l'application monte `/amane/bin` (le
    lanceur) et `/amane/secrets-application` (les identifiants de sa base) ;
    un volume du manifeste à cet endroit les aurait recouverts ou serait
    entré en conflit avec eux ;
  - **URL de la base** (`base_de_donnees.variables`) : une valeur contenant
    `://` doit être une URL PostgreSQL — `postgres`, `postgresql`, avec ou
    sans pilote (`postgresql+asyncpg`) ou préfixe `jdbc:`. `file://`,
    `gopher://`, `http://`, `mysql://` sont refusés. Les valeurs sans schéma
    (`{hote}`, comme Listmonk) restent acceptées. Les `variables` libres de
    l'application ne sont pas concernées (`app-multi` y déclare légitimement
    `redis://redis:6379`).
- **Preuve avant** : campagne → les **6/6** manifestes dangereux acceptés ;
  nouveaux tests → **24 cas acceptés à tort** (15 chemins réservés,
  4 chemins non normalisés, 5 schémas)
  (`docs/tests/artifacts-securite/d05-avant.txt`).
- **Preuve après** : `ManifesteDurciTests`, `PileAvecApplicationTests`,
  `ManifesteTests` → **23 tests OK** ; campagne D-05 → **5/6 refusés**, reste
  `commande sh -c curl` (`docs/tests/artifacts-securite/d05-apres.txt`).
- **Tests ajoutés** : `tenants/tests.py` —
  `ManifesteDurciTests` (chemins réservés, chemins non normalisés, chemins
  applicatifs voisins acceptés — `/etcetera`, `/opt/amane-data`,
  `/var/lib/app` —, schémas de la base, **manifestes réels du laboratoire**
  `app-egress`, `app-migrations`, `app-multi`, `listmonk` toujours valides) et
  `PileAvecApplicationTests.test_l_application_n_a_aucun_montage_de_l_hote` :
  **verrou** de la requalification — tout montage de l'application est un
  volume nommé déclaré ; il passait déjà avant le correctif, il échouera si le
  gabarit passe un jour à des chemins de l'hôte.
- **Non-régression** : `manage.py test` → **168 tests OK** sous SQLite (ordre
  normal et `--reverse`) et sous PostgreSQL ; suite D → 10/11, seul le cas
  `sh -c curl` de D-05 reste, sur les deux bases.
- **Décision D-05c, élément nouveau** : le manifeste réel
  `ha-lab/app-multi/manifeste.json` démarre par
  `["/bin/sh", "-c", "/application --mode ${MODE:-web} …"]`. Refuser
  `sh -c` casserait une application légitime du banc, sans gain : l'image
  appartient à l'éditeur tiers, qui y place déjà le code qu'il veut, et le
  réseau `internal` empêche `curl` de sortir (A-05).
- **Décision D-05c appliquée au harnais** : le cas « commande sh -c curl »
  quitte la liste des refus de `D05ManifesteDangereuxTests` et devient un test
  d'acceptation explicite (`test_commande_shell_acceptee_decision_d05c`), avec
  la justification dans la docstring : la décision est verrouillée et visible,
  pas simplement effacée.
- **Commit** : `78d4749` — `fix(securite): D-05 — volumes réservés et URL PostgreSQL dans le manifeste` (poussé sur `main3`, clôture du lot 1).
- **Registre** : `docs/tests/REGISTRE.md`, ligne D-05 → PASS.

### 2026-12-01 — Clôture du lot 1 (portail Django)

- **Suite D de la campagne : 12/12** sous SQLite et sous PostgreSQL 17
  (`docs/tests/artifacts-securite/lot1-d-apres.txt`), contre 5/11 au départ
  (`lot1-d-avant.txt`). Registre : groupe D **6/6 PASS**.
- **Suite Django : 168 tests OK** (138 au départ), SQLite dans les deux ordres
  et PostgreSQL.
- Corrigés : D-01, D-02, D-03, S1, D-06, D-05. Constat ajouté : S5
  (`runserver`, lot 4).
- Décisions prises : D-02b (refus immédiat, appliqué par défaut, à
  confirmer), D-05c (commande non filtrée, validée).
- Reste en suspens pour ce périmètre : D-02c (cluster en service à
  l'expiration d'une licence, affichage au portail).
- Conteneur PostgreSQL jetable `amane-dtests-pg` arrêté (lancé avec `--rm`).

### 2026-12-01 — Lot 2 — F1 — pgAdmin

- **Statut** : 🟢 Corrigé
- **Constat aggravé à la lecture du gabarit** : au-delà de ce que relevait
  A-05, `PGADMIN_CONFIG_SERVER_MODE: "False"` met pgAdmin en **mode bureau,
  sans aucune page de connexion** (le mot de passe pgAdmin généré n'était
  jamais demandé), et le point d'entrée sourçait le fichier des secrets,
  écrit au format `export CLE='valeur'` : **les quatre mots de passe
  PostgreSQL** (superutilisateur, réplication, rôle `amane`, pgAdmin)
  entraient dans l'environnement de pgAdmin. Le tout publié sur
  `0.0.0.0:5050` et ouvert dans le pare-feu à tout le réseau local.
- **Fichiers** : `templates/tenants/docker-compose.yml.tmpl`,
  `templates/tenants/install-linux.sh.tmpl`,
  `templates/tenants/install-windows.bat.tmpl`, `tenants/services.py`,
  `tenants/api_espace.py`, `frontend/src/types/index.ts`,
  `frontend/src/pages/MonEspacePage.tsx`, `ACCES-INTERFACES.md`,
  `tenants/tests.py`
- **Correctif** :
  - **désactivé par défaut** : profil Compose `outils` (`docker compose up
    -d` ne le démarre plus), `restart: "no"` (il ne revient pas au
    redémarrage de la machine) ;
  - **local** : publié sur `127.0.0.1:5050` seulement ; 5050 retiré du
    pare-feu des deux installeurs, et **fermé** s'il avait été ouvert par
    une version précédente (`ufw delete` / `firewall-cmd --remove-port` ;
    règle Windows `Amane-PME-Noeud` supprimée puis recréée sans 5050) ;
  - **connexion obligatoire** : `SERVER_MODE=True` (identifiant
    `PGADMIN_EMAIL` + mot de passe généré sur le réseau de la PME),
    `MASTER_PASSWORD_REQUIRED=True` ;
  - **un seul secret dans son environnement** : le fichier est lu dans un
    sous-shell, seul `PGADMIN_DEFAULT_PASSWORD` est exporté ;
  - **mise à jour des machines installées** : les installeurs font
    `docker rm -f pgadmin` avant `docker compose up -d`. Sans cela, l'ancien
    conteneur (ouvert, sans connexion) aurait continué de tourner : Compose
    ignore un service hors profil sans arrêter son conteneur ;
  - **affichage** : fin d'installation (Linux et Windows) et espace PME de la
    console donnent l'adresse locale et les commandes d'activation et
    d'arrêt ; `GET /api/tenants/me/` renvoie `pgadmin.url =
    http://127.0.0.1:5050` et `pgadmin.activation`.
- **Preuve avant** : `PgAdminConfineTests` → les 7 tests F1 échouent sur les
  gabarits d'origine (`docs/tests/artifacts-securite/f1-avant.txt`) ; avec le
  fichier de secrets au format réel, l'ancien point d'entrée transmet à
  pgAdmin **4 mots de passe** (`f1-apres.txt`, section « Ancien point
  d'entrée »).
- **Preuve après** (`docs/tests/artifacts-securite/f1-apres.txt`) :
  - `PgAdminConfineTests` → **8 tests OK** ;
  - `docker compose config` sur un compose généré par le portail : pgAdmin
    absent des services par défaut, présent avec `--profile outils`, publié
    `host_ip: 127.0.0.1` ;
  - **vrai pgAdmin 8** lancé avec le nouveau point d'entrée : `/browser/` →
    302 vers `/login` ; mauvais mot de passe → retour à `/login` ; mot de
    passe généré → `/browser/` 200 ;
  - environnement transmis : **1 seul mot de passe** (`PGADMIN_DEFAULT_PASSWORD`).
- **Non-régression** : `manage.py test` → **176 tests OK** (SQLite, ordre
  normal et `--reverse`) ; suite D 12/12 ; console : `tsc -b` et `eslint`
  sans erreur.
- **Effets de bord / limites** :
  - usage changé pour la PME : pgAdmin s'active à la demande, depuis le
    serveur (ou par tunnel SSH, `ssh -L 5050:127.0.0.1:5050 <serveur>`) ;
  - les PME déjà installées gardent l'ancien pgAdmin ouvert **jusqu'à ce que
    l'installeur soit relancé** (ou `docker rm -f pgadmin` à la main) ; à
    prévoir dans la prochaine mise à jour du banc ;
  - **F1b** (nouveau, Moyenne) : le volume `secrets` reste monté dans
    pgAdmin et le fichier des mots de passe y est lisible par son processus
    (mode 0644). Correction propre : un fichier dédié au seul mot de passe
    pgAdmin, écrit par l'orchestrateur (`EcrireEnvSecrets`, Go), et un volume
    à part pour pgAdmin. Laissé ouvert pour ne pas toucher l'amorçage Go
    dans cette étape ;
  - le profil `outils` suppose Docker Compose v2 (profils) : c'est déjà le
    cas des deux installeurs (`docker compose`).
- **Commit** : `bd0ba02` — `fix(securite): F1 — pgAdmin local, désactivé par défaut, connexion obligatoire` (poussé sur `main3`).

### 2026-12-01 — Lot 2 — F2 — Services du cluster (première partie)

- **Statut** : 🟡 Liaison à `NODE_IP` et pare-feu Windows corrigés. Restent : **F2b** (filtrage Linux, décision
  attendue) et l'authentification et le chiffrement d'etcd, PostgreSQL et
  Patroni (**lot 4**).
- **Constat nouveau** : sous Linux, **ufw et firewalld ne filtrent pas les
  ports publiés par Docker**, qui passent par ses propres règles iptables
  (DNAT puis chaîne `FORWARD`), avant celles du pare-feu. Les `ufw allow`
  de l'installeur n'ouvraient donc rien de plus, et un `ufw deny` n'aurait
  rien fermé : sur une machine Linux, etcd, PostgreSQL et Patroni étaient
  joignables depuis **toutes** les interfaces, quel que soit le pare-feu.
  Sous Windows, Docker Desktop publie les ports par un processus de l'hôte :
  le pare-feu Windows s'applique.
- **Fichiers** : `templates/tenants/docker-compose.yml.tmpl`,
  `templates/tenants/docker-compose-temoin.yml.tmpl`,
  `templates/tenants/install-windows.bat.tmpl`,
  `templates/tenants/install-linux.sh.tmpl`, `tenants/tests.py`
- **Correctif** :
  - **liaison à l'IP de la machine** : etcd (2379, 2380, serveur et témoin),
    PostgreSQL (5432) et Patroni (8008) publiés sur
    `${NODE_IP:?NODE_IP absent du .env}` au lieu de toutes les interfaces.
    Efficace sous Linux comme sous Windows : plus d'exposition sur les autres
    cartes (Wi-Fi public, VPN, réseaux de VM). Sans `NODE_IP`, la pile refuse
    de démarrer avec un message explicite au lieu de publier partout ;
  - **pare-feu Windows limité en source** : règles recréées par
    `New-NetFirewallRule … -RemoteAddress LocalSubnet,100.64.0.0/10` (réseau
    local de la machine + réseau Tailscale du banc), après suppression des
    règles des versions précédentes, ouvertes à toute adresse. `100.64.0.0/10`
    est nécessaire : l'interface Tailscale est en /32 sous Windows, et
    `LocalSubnet` seul aurait exclu les pairs du banc ;
  - **installeur Linux** : commentaire corrigé, il ne prétend plus que ufw
    protège ces ports.
- **Preuve avant** : `PortsDuClusterTests` → **14 échecs** (6 publications
  sur toutes les interfaces, règles Windows sans restriction de source)
  (`docs/tests/artifacts-securite/f2-avant.txt`).
- **Preuve après** (`docs/tests/artifacts-securite/f2-apres.txt`) :
  - `PortsDuClusterTests` → 3 tests OK ;
  - `docker compose config` sur les composes générés : `host_ip` = `NODE_IP`
    pour les 6 publications ; sans `NODE_IP` → `rc=1`, « NODE_IP absent du
    .env » ;
  - **Docker Desktop sous Windows respecte la liaison** (cas d'enorah) :
    serveur publié sur `192.168.7.7` → 200 par cette IP, connexion refusée
    par `127.0.0.1`, l'Ethernet et Tailscale ;
  - syntaxe de la règle Windows validée par `-WhatIf` (aucune règle créée).
- **Non-régression** : `manage.py test` → **179 tests OK** (ordre normal et
  `--reverse`) ; suite D 12/12. `test_etcd_et_postgresql_joignables_par_les_autres_machines`
  et `test_pare_feu` adaptés à la nouvelle forme.
- **Effets de bord / limites** :
  - sur le serveur lui-même, etcd, PostgreSQL et Patroni ne répondent plus
    sur `127.0.0.1` : passer par `NODE_IP` ou par `docker exec` (les
    installeurs et la pile n'utilisent pas `localhost`, vérifié) ;
  - si l'IP de la machine change (DHCP), la pile ne démarre plus. Elle était
    déjà inutilisable dans ce cas (les membres etcd et Patroni annoncent
    `NODE_IP`), mais l'échec est maintenant immédiat : IP fixe à exiger
    dans la fiche d'installation ;
  - **la restriction de source ne vaut que sous Windows** tant que F2b n'est
    pas traité. Décision du 2026-12-01 (option 2) : pas de règles iptables
    `DOCKER-USER` ; F2b est traité au lot 4 par le maillage WireGuard, qui
    ouvre ce lot ;
  - **etcd reste sans authentification et PostgreSQL sans TLS** : une machine
    du réseau local peut encore écrire dans etcd. Seuls l'authentification
    et le chiffrement (lot 4 : TLS etcd, SSL PostgreSQL, authentification
    Patroni, ou maillage WireGuard) ferment ce risque.
- **Commit** : `de18341` — `fix(securite): F2 — services du cluster liés à NODE_IP, pare-feu Windows limité au réseau local` (poussé sur `main3`).

### 2026-12-01 — Lot 2 — F3 — Jetons de la pile

- **Statut** : 🟡 Fichiers protégés et jeton du relais sorti du compose ;
  l'orchestrateur lit `AMANE_JETON`. Reste
  **F3b** : faire passer le gabarit de `-jeton=` à `AMANE_JETON`, après
  republication de l'image de l'orchestrateur.
- **Requalification** : le constat d'A-05 (`docker inspect` montre les
  jetons de `ss-node`) suppose l'accès à Docker, **équivalent à root** : qui
  l'a lit aussi les volumes. La procédure prévue (fichiers `*_FILE` lus par
  `ss-node`) n'aurait donc rien protégé. Les fuites réelles vers des
  **comptes ordinaires** de la machine sont ailleurs :
  - **Linux** : `/opt/amane-pme` créé sans restriction ; `.env` (jeton
    d'enregistrement) et `docker-compose.yml` (jeton du relais, écrit en dur)
    en `rw-r--r--`, lisibles par tout compte local ;
  - **Windows** : sous `ProgramData`, l'héritage donne la lecture à
    `BUILTIN\Utilisateurs` (constaté sur ce poste) : `.env` lisible par tout
    compte local ;
  - **argument de ligne de commande** : `-jeton=${REGISTRATION_TOKEN}` pour
    `amane-init` et `amane-temoin` ; sous Linux, `ps` montre les lignes de
    commande des processus des conteneurs à tous les utilisateurs de l'hôte ;
  - **voie par jeton** : le compose, téléchargeable avec le seul jeton
    d'enregistrement (`/api/tenants/pme/compose/?token=`), contenait le jeton
    du relais (aggrave S2).
- **Fichiers** : `tenants/services.py`, `templates/tenants/docker-compose.yml.tmpl`,
  `templates/tenants/install-linux.sh.tmpl`,
  `templates/tenants/install-windows.bat.tmpl`, `tenants/tests.py`,
  `orchestrator-go/cmd/orchestrator/pme.go`,
  `orchestrator-go/cmd/orchestrator/pme_test.go`
- **Correctif** :
  - **Linux** : `chmod 700` sur le dossier d'installation **avant** d'y écrire
    le moindre secret, puis `chmod 600` sur `.env` et `docker-compose.yml` ;
  - **Windows** : `icacls /inheritance:r` puis contrôle total à SYSTEM
    (`S-1-5-18`) et Administrateurs (`S-1-5-32-544`) seulement, par SID pour
    ne pas dépendre de la langue de Windows ; fait avant l'écriture du `.env` ;
  - **jeton du relais** : retiré du compose (`RELAY_AUTH_TOKEN:
    "${RELAY_AUTH_TOKEN:-}"`) et déposé par l'**installeur serveur** dans le
    `.env` protégé. La voie par jeton d'enregistrement ne le donne plus ;
    l'installeur, lui, n'est téléchargeable qu'avec une session du portail ;
  - **orchestrateur Go** : `jetonEnregistrement` — le drapeau `-jeton` reste
    prioritaire (piles installées), sinon la variable `AMANE_JETON`, lisible
    seulement par le propriétaire du processus et root. Rétrocompatible.
- **Preuve avant** (`docs/tests/artifacts-securite/f3-avant.txt`) : 4 tests
  en échec ou en erreur sur le code d'origine ; tests Go non compilables
  (rien ne lit `AMANE_JETON`) ; séquence de l'installeur Linux rejouée :
  `.env` en `-rw-r--r--`, **lu par un utilisateur ordinaire**.
- **Preuve après** (`docs/tests/artifacts-securite/f3-apres.txt`) :
  - `JetonRelaisTests` et `FichiersDeLaPileProtegesTests` → 6 tests OK ;
  - `go test ./cmd/orchestrator/` → OK, dont `TestCmdInitJetonParVariable`
    (jeton transmis au portail et jeton de cluster etcd dérivés
    d'`AMANE_JETON`) ;
  - Linux (conteneur Alpine, umask 022) : `drwx------` /
    `-rw-------` ×2, lecture **refusée** à un utilisateur ordinaire ;
  - Windows (commande `icacls` de l'installeur sur un dossier jetable) :
    héritage coupé, SYSTEM et Administrateurs seuls ; lecture refusée depuis
    une session **non élevée**, même d'un compte administrateur.
- **Non-régression** : `manage.py test` → **181 tests OK** ; paquet Go
  `cmd/orchestrator` OK (fichiers au format `gofmt`, aux fins de ligne près).
- **Effets de bord / limites** :
  - **Windows : les commandes `docker compose` de la PME (pgAdmin, arrêt,
    redémarrage) se lancent depuis une invite de commandes administrateur**
    (élevée) ; l'installeur l'indique. La tâche planifiée tourne en SYSTEM :
    le démarrage au boot n'est pas touché ;
  - **mise à jour** : une machine déjà installée garde son ancien compose
    (avec le jeton du relais en dur) et ses fichiers lisibles jusqu'à ce que
    l'installeur soit relancé ; à la relance, le nouveau `.env` contient le
    jeton et les droits sont corrigés ;
  - **F3b** : tant que le gabarit passe `-jeton=`, le jeton reste visible par
    `ps` sous Linux. La bascule vers `AMANE_JETON` exige l'image
    d'orchestrateur reconstruite (`scripts/publier-pile.sh`) **avant** la mise
    à jour du portail : avec l'ancienne image, `init` attendrait le portail
    10 minutes puis échouerait (échec sûr : aucun cluster séparé créé, mais
    la pile ne démarre pas) ;
  - `docker inspect ss-node` montre toujours les jetons : accepté, l'accès à
    Docker vaut root.
- **Commit** : `c3242ef` — `fix(securite): F3 — dossier d'installation protégé, jeton du relais hors du compose` (poussé sur `main3`).

### 2026-12-01 — Note — test Go cassé par la rédaction des secrets

En lançant `go test ./...` dans `orchestrator-go` pendant F3 :
`lanceur/TestRendreDatabaseURL` échoue. Cause : le commit `633f1b4`
(« redacte les secrets reels… ») a remplacé le mot de passe **fictif** du jeu
d'essai (`s3cr3t-Base64_url`) par `MOTDEPASSE_DB_REDACT` dans l'**assertion**
seulement, pas dans la donnée d'entrée. Ce n'était pas un secret réel. Échec
antérieur à ce suivi, sans lien avec F3, resté invisible faute de CI qui
lance ce paquet sur chaque commit. **Corrigé** (commit séparé) : la valeur
attendue du jeu d'essai est rétablie ; `go test ./...` dans `orchestrator-go`
→ **14 paquets OK, aucun échec** (`d0b65ea`).

Le même commit `633f1b4` avait remplacé d'autres valeurs **fictives ou de
laboratoire** par des marqueurs. **Décision du 2026-12-01 (option 3) : ne pas
remettre de mot de passe en clair dans le dépôt**, même de laboratoire ; les
valeurs se fournissent par l'environnement (mécanisme de l'équipe,
`tools/bench/.env.example` et `tools/bench/inject-secrets.sh`, `58eff2f`).

| Fichier | État | Suite |
|---|---|---|
| `spike/node/src/sauvegarde.rs` (l. 426) | Assertion déjà rétablie par l'équipe (`abc-123`, donnée d'essai) | — |
| `spike/docker-compose.yml` (`PG_URL` ×3) | Laissé tel quel : `${AMANE_POSTGRES_PASSWORD:-MOTDEPASSE_DB_REDACT}` | Fournir `AMANE_POSTGRES_PASSWORD` (mot de passe de la base du spike) avant `docker compose up` |
| `ha-lab/docker-compose.yml` (`DATABASE_URL` ×4, profil `apps-test`) | Laissé tel quel | Fournir `AMANE_POSTGRES_PASSWORD` (mot de passe de la base du laboratoire) |
| `ha-lab/app-*/main_test.go` (×3) | Laissé tel quel | Lancer les tests avec `DATABASE_URL` |
| `tools/a07-rejouer-generation.py` | **Corrigé** : défaut fictif de même format (`"a" * 64`) ; le jeton réel du banc n'est jamais écrit, il passe par `AMANE_RELAY_AUTH_TOKEN` | — |
| `spike/node/src/config.rs` | **Corrigé** : exemple neutre (`<mot de passe>`) dans le commentaire | — |

Point d'attention : la **même** variable `AMANE_POSTGRES_PASSWORD` sert au
spike et au laboratoire HA, dont les bases n'ont pas le même mot de passe
dans leurs composes respectifs. Un `.env` commun ne peut convenir aux deux :
à séparer (`AMANE_SPIKE_PG_PASSWORD`, `AMANE_HALAB_PG_PASSWORD`) si les deux
laboratoires doivent tourner depuis la même configuration.


### 2026-12-01 — Lot 2 — S2a — Jeton d'enregistrement dans l'en-tête

- **Statut** : 🟢 Corrigé (commit et push autonomes, consigne du
  2026-12-01 : enchaîner les étapes sans attendre le feu vert).
- **Fichiers** : `tenants/jeton.py` (nouveau), `devices/api_cluster_status.py`,
  `tenants/api_pme.py`, `dashboard/api_images.py`,
  `templates/tenants/install-linux.sh.tmpl`,
  `templates/tenants/install-windows.bat.tmpl`,
  `orchestrator-go/portail/portail.go`, `tenants/tests.py`,
  `orchestrator-go/portail/portail_test.go`,
  `orchestrator-go/cmd/orchestrator/pme_test.go`
- **Correctif** :
  - **portail** : `jeton_enregistrement(request)` lit
    `Authorization: Bearer <jeton>` ; `?token=` reste accepté pour la
    transition, avec un avertissement journalisé **sans le jeton**. L'en-tête
    l'emporte sur l'URL. Appliqué aux trois routes de la voie PME
    (`cluster-status`, compose PME, image du nœud) ; l'annonce
    (`devices/register/`) recevait déjà le jeton dans le corps JSON ;
  - **installeurs** Linux (`curl -H`) et Windows (`-Headers @{Authorization=…}`) :
    plus aucun jeton dans une URL ;
  - **orchestrateur Go** (`Pairs`) : en-tête seul ; si un portail antérieur à
    S2a répond 400, une seule nouvelle tentative avec `?token=`, pour que
    l'image puisse être publiée **avant** le portail (même ordre que F3b) ;
    un refus 403 n'est jamais répété.
- **Preuve avant** (`docs/tests/artifacts-securite/s2a-avant.txt`) :
  `JetonEnTeteTests` → 7 échecs (en-tête ignoré : 400 ; installeurs avec
  `?token=`) ; `TestPairs…` → 2 échecs (jeton dans l'URL, pas d'en-tête).
- **Preuve après** (`docs/tests/artifacts-securite/s2a-apres.txt`) :
  `JetonEnTeteTests` → 6 tests OK ; `portail` (Go) → 8 tests OK, dont le
  repli vers un ancien portail (2 requêtes) et l'absence de repli sur 403 ;
  `go test ./...` → 14 paquets OK.
- **Non-régression** : `manage.py test` → **187 tests OK** (ordre normal et
  `--reverse`) ; suite D 12/12. Tests adaptés : installeur (`/compose/?type=`
  au lieu de `?token=`), `TestCmdInitJetonParVariable` (jeton lu dans
  l'en-tête).
- **Effets de bord / limites** :
  - les piles déjà installées (orchestrateur d'avant S2a) envoient encore
    `?token=` : accepté et journalisé jusqu'à leur mise à jour ;
  - ordre de déploiement inchangé : image de l'orchestrateur puis portail
    (le repli couvre l'intervalle) ;
  - **tests de contrats** (`tests/`) non lancés : le module demande
    `go mod tidy` (`go: updates to go.mod needed`), état antérieur à ce
    suivi ; non modifié ici.
- **Commit** : `91725ff` — `fix(securite): S2a — jeton d'enregistrement dans l'en-tête Authorization, plus dans l'URL` (poussé sur `main3`).

### 2026-12-01 — Lot 2 — S2b — Rotation du jeton d'enregistrement

- **Statut** : 🟢 Corrigé (commit et push autonomes).
- **Fichiers** : `tenants/models.py`, `tenants/migrations/0004_rotation_jeton.py`,
  `tenants/views.py`, `tenants/api_espace.py`, `tenants/urls_api.py`,
  `devices/api_register.py`, `devices/api_cluster_status.py`,
  `tenants/api_pme.py`, `dashboard/api_images.py`,
  `frontend/src/api/client.ts`, `frontend/src/pages/TenantDetail.tsx`,
  `frontend/src/pages/MonEspacePage.tsx`, `tenants/tests.py`
- **Correctif** :
  - `Tenant.regenerer_jeton()` : nouveau jeton (UUID v4) ; l'ancien est
    conservé avec une fin de validité à **7 jours**
    (`DUREE_RECOUVREMENT_JETON`), le temps de relancer l'installeur sur
    chaque machine. Une seconde rotation invalide aussitôt le jeton
    d'avant-dernier rang ;
  - `Tenant.objects.par_jeton(jeton)` : tenant actif dont c'est le jeton
    courant, ou l'ancien encore en recouvrement. Utilisé par les **quatre**
    routes de la voie PME (annonce, état du cluster, compose PME, image du
    nœud) ;
  - routes : `POST /api/tenants/<id>/regenerer-jeton/` (éditeur, staff) et
    `POST /api/tenants/me/jeton/regenerer/` (la PME, pour son seul tenant) ;
    chaque rotation est journalisée (auteur, tenant), sans le jeton ;
  - console : bouton « Régénérer le jeton » sur la fiche client (éditeur) et
    carte « Jeton d'installation » dans l'espace PME, avec confirmation qui
    rappelle le délai de 7 jours ;
  - migration `0004_rotation_jeton` : deux champs nullables, sans effet sur
    les tenants existants.
- **Preuve avant** (`docs/tests/artifacts-securite/s2b-avant.txt`) :
  `RotationJetonTests` → 6 échecs sur 7 (aucune route de rotation, ancien
  jeton jamais accepté) ; seul « ancien refusé après recouvrement » passait,
  trivialement.
- **Preuve après** (`docs/tests/artifacts-securite/s2b-apres.txt`) :
  `RotationJetonTests` → 7 tests OK (ancien et nouveau acceptés pendant le
  recouvrement sur l'annonce, l'état du cluster et le compose ; ancien
  refusé après ; double rotation ; routes PME et éditeur ; refus sans droit).
- **Non-régression** : `manage.py test` → **194 tests OK** sous SQLite (ordre
  normal et `--reverse`) et sous PostgreSQL 17 ; suite D 12/12 (PostgreSQL) ;
  `makemigrations --check` sans changement ; console `tsc -b` et `eslint`
  sans erreur.
- **Effets de bord / limites** :
  - après la rotation, **chaque machine doit être réinstallée** (installeur
    retéléchargé, qui embarque le nouveau jeton) dans les 7 jours. Passé ce
    délai, les machines non réinstallées ne s'annoncent plus (le nœud absorbe
    le refus, le cluster continue de tourner) et `init` échoue au prochain
    redémarrage. Pas de redistribution automatique du nouveau jeton : elle
    supposerait que le nœud puisse réécrire son `.env`, protégé (F3) ;
  - le jeton du relais n'en dépend pas (dérivé de l'identifiant du tenant,
    ADR-011) : sa rotation reste à prévoir à part (compteur de version dans
    la dérivation).
- **Commit** : `d134c53` — `fix(securite): S2b — rotation du jeton d'enregistrement avec recouvrement de 7 jours` (poussé sur `main3`).

### 2026-12-01 — Lot 2 — F4 — Moindre privilège de l'application hébergée

- **Statut** : 🟡 Application durcie (commit et push autonomes). Les services
  du cluster deviennent **F4b** (voir limites).
- **Fichiers** : `templates/tenants/docker-compose.yml.tmpl`, `tenants/tests.py`
- **Correctif** : service `amane-application` —
  `security_opt: ["no-new-privileges:true"]` (aucune élévation par binaire
  setuid) et `cap_drop: [NET_RAW, MKNOD, SYS_CHROOT, SETFCAP, SETPCAP,
  AUDIT_WRITE]`. `NET_RAW` retiré : plus de socket brute, donc plus
  d'usurpation ARP ou IP sur le réseau interne partagé avec le nœud et
  HAProxy. **Pas de `cap_drop: ALL`** : les images qui démarrent en root
  puis changent d'utilisateur (`gosu`, `su-exec`, `setpriv`) s'arrêteraient.
- **Preuve avant** : `test_l_application_est_privee_des_privileges_inutiles`
  → échec (`security_opt` absent) (`docs/tests/artifacts-securite/f4-avant.txt`).
- **Preuve après** (`docs/tests/artifacts-securite/f4-apres.txt`) :
  `PileAvecApplicationTests` → 8 tests OK ; **vraies images** :
  `redis:7-alpine` (root puis `su-exec redis`) fonctionne avec ces options
  (`PONG`, processus sous `redis`) mais **s'arrête avec `cap_drop: ALL`**
  (`setresuid failed`, code 127) ; `ping` refusé sans `NET_RAW`, possible
  sans les options.
- **Non-régression** : `manage.py test` → **196 tests OK** ; suite D 12/12.
- **Effets de bord / limites** :
  - une application qui a besoin d'une socket brute (`ping`, outils réseau)
    ou de binaires setuid (`sudo`) ne fonctionnera plus ; aucune des
    applications du laboratoire n'est concernée (manifestes relus) ;
  - l'uid de l'application reste celui de son image (décision F4b
    recommandée : pas d'uid imposé, `user:` facultatif dans le manifeste) ;
  - **F4b** : `ss-node`, etcd, Spilo et l'orchestrateur restent en root sans
    ces options. Les durcir exige de reconstruire les images (`USER` non root
    pour `ss-node`, droits des volumes préparés par `amane-init`) et de
    vérifier la bascule PostgreSQL sur le banc : non fait à l'aveugle.
- **Commit** : `14035c8` — `fix(securite): F4 — application hébergée sans élévation ni socket brute` (poussé sur `main3`).

### 2026-12-01 — Lot 2 — F1b — Fichier de secrets dédié à pgAdmin (partie orchestrateur)

- **Statut** : 🟡 Orchestrateur prêt et testé ; le **gabarit** bascule avec
  F3b, après republication de l'image (voir « Bascule à la prochaine
  publication des images »).
- **Fichiers** : `orchestrator-go/bootstrap/secrets.go`,
  `orchestrator-go/cmd/orchestrator/main.go`,
  `orchestrator-go/cmd/orchestrator/pme.go`, tests Go associés
- **Correctif** :
  - `bootstrap.EcrireEnvPgAdmin` : fichier contenant le **seul**
    `PGADMIN_DEFAULT_PASSWORD` ;
  - orchestrateur : drapeau `-secrets-pgadmin <fichier>`, écrit juste après
    le fichier des secrets du cluster ;
  - `init` : drapeau `-dossier-secrets-pgadmin <dossier>`, préparé avec les
    mêmes droits que les autres dossiers de secrets.
- **Pourquoi pas le gabarit tout de suite** : avec l'image actuelle de
  l'orchestrateur, un drapeau inconnu arrête `init` (`flag provided but not
  defined`, constaté dans la preuve avant) et donc **toute la pile**, pas
  seulement pgAdmin.
- **Preuve avant** (`docs/tests/artifacts-securite/f1b-avant.txt`) :
  `undefined: EcrireEnvPgAdmin` ; `flag provided but not defined:
  -dossier-secrets-pgadmin`.
- **Preuve après** (`docs/tests/artifacts-securite/f1b-apres.txt`) :
  `TestEcrireEnvPgAdminSeulSonMotDePasse` (aucun mot de passe du cluster
  dans le fichier), `TestCmdInitPrepareLesSecretsDePgAdmin` → OK ;
  `go test ./...` → 14 paquets OK.
- **Commit** : `a10d11e` — `fix(securite): F1b — orchestrateur prêt à écrire un fichier de secrets dédié à pgAdmin` (poussé sur `main3`).

### Bascule à la prochaine publication des images (F3b, F1b)

> **Remplacé le 2026-12-02** (voir F4b) : le gabarit suit le niveau de l'image
> publiée, il n'y a plus rien à modifier à la main. Conservé pour mémoire.

À faire **dans cet ordre** : 1) reconstruire et publier l'image de
l'orchestrateur (`scripts/publier-pile.sh`), qui contient `AMANE_JETON` (F3),
`-secrets-pgadmin` et `-dossier-secrets-pgadmin` (F1b) ; 2) seulement ensuite,
appliquer au gabarit et déployer le portail :

- **F3b** — `amane-init` et `amane-temoin` (serveur et témoin) : retirer
  `-jeton=${REGISTRATION_TOKEN}` de `command` et ajouter
  `environment: { AMANE_JETON: "${REGISTRATION_TOKEN}" }` ;
- **F1b** — `amane-init` : ajouter `-dossier-secrets-pgadmin=/amane/secrets-pgadmin`
  et le volume `secrets-pgadmin:/amane/secrets-pgadmin` ;
  `amane-orchestrateur` : ajouter `-secrets-pgadmin=/amane/secrets-pgadmin/pgadmin.env`
  et le même volume ; `pgadmin` : remplacer `secrets:/amane/secrets:ro` par
  `secrets-pgadmin:/amane/secrets-pgadmin:ro` et lire
  `/amane/secrets-pgadmin/pgadmin.env` dans son point d'entrée ; déclarer le
  volume `secrets-pgadmin`.

Le repli de S2a (en-tête puis URL) rend l'image compatible avec l'ancien
portail : publier l'image d'abord ne casse rien.

### 2026-12-01 — Lot 3 — C-02 — Points de petit ordre X25519

- **Statut** : 🟢 Corrigé (commit et push autonomes).
- **Fichiers** : `spike/crates/ss-crypto/src/device_key.rs`,
  `spike/crates/ss-crypto/src/lib.rs` (test C-02)
- **Correctif** : après chaque échange X25519 (`seal_dek` et
  `open_sealed_dek`), `shared.was_contributory()` (fourni par
  `x25519-dalek` 2.0.1 — aucune primitive écrite à la main, règle 1) ; un
  secret non contributif (clé de petit ordre, RFC 7748 § 5.2) →
  `CryptoError::InvalidPublicKey`, avant toute dérivation ou déchiffrement.
- **Test réécrit** : la version de la campagne affirmait le défaut (« les 7
  vecteurs sont acceptés ») et échouait pour une autre raison (l'ouverture
  avec une clé nulle ne réussit pas, la dérivation incluant la clé publique du
  destinataire). Il affirme maintenant le comportement du plan : **rejet des
  7 vecteurs**, au scellement comme à l'ouverture (clé éphémère falsifiée),
  et un contrôle positif (clé légitime).
- **Preuve avant** (`docs/tests/artifacts-securite/c02-avant.txt`) : sur le
  code d'origine, `seal_dek` scelle avec le point à l'infini (`Ok(80)`).
- **Preuve après** (`docs/tests/artifacts-securite/c02-apres.txt`) :
  `cargo test -p ss-crypto` → **36 tests OK**.
- **Non-régression** : workspace `spike` complet (nœud 40, relais 7,
  `ss-consensus` 21, `ss-crypto` 36, `ss-journal` 4) et `core-rust`
  (`ss-client` 7) verts, via `rust:1.88-bookworm`.
- **Registre** : C-02 → PASS.
- **Commit** : `4563934` — `fix(securite): C-02 — refuser les clés X25519 de petit ordre au scellement de la DEK` (poussé sur `main3`).

### 2026-12-01 — Lot 3 — C-05 / C-06 — Journal : trames bornées, fin tronquée réparable, époque monotone

- **Statut** : 🟢 Corrigé (commit et push autonomes). Décision C-05 appliquée
  (recommandation : erreur par défaut + réparation explicite au démarrage).
- **Fichiers** : `spike/crates/ss-journal/src/{error,journal,lib}.rs`,
  `spike/node/src/cmd/run.rs`
- **Correctif** :
  - `TAILLE_MAX_TRAME` = 16 Mio : une longueur supérieure → `Corrupted`,
    **avant** toute allocation (plus d'allocation de 4 Gio) ;
  - ouverture : une trame (ou un en-tête) qui dépasse la fin du fichier →
    nouvelle erreur `TrameTronquee { index, octets_valides }`, au lieu d'un
    `break` silencieux ;
  - `Journal::reparer(chemin)` : coupe le fichier à la dernière trame
    complète et renvoie le nombre d'octets retirés ; ne « répare » jamais une
    longueur hostile (corruption) ;
  - lecture : une trame incomplète après validation → `Corrupted` ;
  - **C-06** : le journal retient l'époque de sa dernière entrée (relue et
    déchiffrée à l'ouverture) ; `append` refuse une époque inférieure →
    nouvelle erreur `EpochRegression { derniere, recue }`. Même époque ou
    supérieure : acceptée ;
  - **nœud** : `ouvrir_journal` répare une fin tronquée au démarrage et
    l'affiche (index, octets retirés), au lieu de refuser de démarrer.
- **Tests réécrits** (la campagne affirmait le défaut, et C-06 se terminait
  par un `panic!` « BLOQUE ») : torn write, longueur hostile, en-tête tronqué,
  réparation (entrées complètes conservées, journal sain inchangé, longueur
  hostile non réparée), lecture d'une longueur hostile, régression d'époque
  y compris après réouverture.
- **Preuve avant** (`docs/tests/artifacts-securite/c05-c06-avant.txt`) : sur le
  code d'origine, les tests ne compilent pas (`EpochRegression`,
  `TrameTronquee`, `reparer` inexistants).
- **Preuve après** (`docs/tests/artifacts-securite/c05-c06-apres.txt`) :
  `ss-journal` → 4 tests OK ; workspace `spike` et `core-rust` verts.
- **Effets de bord / limites** :
  - l'ouverture déchiffre désormais la dernière entrée : un journal ouvert
    avec une mauvaise DEK échoue à l'ouverture (`Crypto`) plutôt qu'à la
    première lecture ;
  - `ss-node delist` ouvre le journal sans réparation : une fin tronquée y
    remonte en erreur, à l'administrateur de relancer le nœud (qui répare).
- **Registre** : C-05 → PASS, C-06 → BLOQUE → PASS ; groupe C **6/6 PASS**.
- **Commit** : `6e9a6cc` — `fix(securite): C-05/C-06 — journal : trames bornées, fin tronquée réparable, époque monotone` (poussé sur `main3`).

### 2026-12-01 — Lot 3 — CI-01 — Tests Rust en CI

- **Statut** : 🟢 Corrigé (commit et push autonomes). **Premier passage
  complet sur GitHub : succès** (run `46765651948`, commit `5096544` : job
  `spike` 2 min 43 s, job `core-rust` 41 s). Les passages sur `0750d11` et
  `89b614f` ont été annulés par les push suivants (`cancel-in-progress`).
- **Fichier** : `.github/workflows/build-rust.yml` (nouveau)
- **Correctif** : deux jobs dans l'image `rust:1.88-bookworm` (celle du
  Dockerfile du nœud) — `spike` : `cargo test --workspace --locked
  --no-fail-fast` (socle, nœud, relais) ; `core-rust` : `cargo test -p
  ss-client --locked`. Cache du registre Cargo et des `target/`. Déclenché
  sur `main`, **`main3`** et les pull requests. Placé après C-02, C-05, C-06
  et N-01 : il démarre vert.
- **Preuve** : commandes de la CI rejouées à l'identique dans la même image
  → `spike` : 5 paquets verts (nœud 40, relais 7, `ss-consensus` 21,
  `ss-crypto` 36, `ss-journal` 4) ; `core-rust` : `ss-client` 7 ; YAML
  validé.
- **Constat CI-02** (nouveau, Moyenne) : les autres workflows ne se
  déclenchent que sur `main`. Les étendre à `main3` est une ligne par
  fichier, mais `proto-contract` échouerait aujourd'hui (le module `tests/`
  demande `go mod tidy`) : à faire après sa remise au vert.
- **Commit** : `0750d11` — `ci: tests Rust du socle, du nœud, du relais et du SDK client (CI-01)` (poussé sur `main3`).

### 2026-12-01 — Lot 5 — Re-test de N-03 et N-04 (corrigés par l'équipe)

- **N-03 — codes d'enrôlement** : 🟢 **PASS** après une correction.
  - Relu : comparaison en temps constant (`subtle`), plus d'effacement de
    tous les codes après des échecs, limite de 5 échecs par IP et par
    minute avec 429.
  - **Défaut trouvé** : l'IP de la limite était la **première entrée de
    `X-Forwarded-For`**, fournie par le client. `ss-node` étant joint
    directement (`:9001`, sans proxy), changer l'en-tête à chaque essai
    contournait la limite. **Corrigé** : `ip_pour_limite` retient l'adresse
    de la connexion ; test `x_forwarded_for_ignore`.
  - Fichier : `spike/node/src/auth/routes.rs`. Preuve :
    `docs/tests/artifacts-securite/n03-n04-retest.txt` (`cargo test -p node`
    → 41 tests OK).
  - Limite : si Docker publie le port par son proxy en espace utilisateur,
    les clients peuvent apparaître sous l'adresse de la passerelle Docker ; la
    limite devient alors commune à tous (plus stricte, jamais contournable).
- **N-04 — sauvegarde en flux** : 🟢 **PASS** sur inspection (comme le FAIL
  initial, établi par lecture du code) : `pg_dump` lu par morceaux de 64 Ko,
  AEAD par morceau (contexte en-tête + index), fichier temporaire chiffré,
  index des offsets, envoi au relais en flux. **Réserves** : mesure RSS sur un
  dump de 5 Go non rejouée ici ; la **restauration** (`deballer`) charge
  encore le blob entier en mémoire.
- **Registre** : N-03 → PASS, N-04 → PASS ; groupe N **6/6**.
- **Commit** : `89b614f` — `fix(securite): N-03 — la limite d'enrôlement ne lit plus X-Forwarded-For` (poussé sur `main3`).

### 2026-12-01 — Lot 3 — CI-02 — Workflows qui ignorent `main3`

- **Statut** : 🟡 Module `tests/` remis au vert ; déclencheurs **non**
  modifiés, volontairement.
- **Correctif** : `go mod tidy` dans `tests/` — seule l'indirecte
  `golang.org/x/text` passe de 0.37.0 à 0.41.0, version déjà exigée par
  `orchestrator-go` (importé par `replace`). `go test ./contracts/` → **OK**
  (il refusait de se lancer : `go: updates to go.mod needed`).
- **Pourquoi ne pas simplement ajouter `main3` aux déclencheurs** :
  - `proto-contract` compare le proto à la branche **`main`**
    (`buf breaking … against: .git#branch=main`) : les évolutions voulues de
    la V3 (retrait du proto V1) y apparaîtraient comme des ruptures, et le
    workflow serait rouge en permanence. Il faut d'abord choisir la référence
    de comparaison de `main3` (son propre historique, ou un tag V3) ;
  - `build-go` impose des seuils de couverture (70 % agrégé, 60 % par paquet)
    mesurés avec un etcd réel : non vérifiable sur ce poste ;
  - `security-scan` et `integration-tests` : non rejoués ici.
- **Recommandation** : décider de la référence `buf breaking` pour `main3`,
  puis étendre les quatre workflows en une fois, en surveillant leur premier
  passage. En attendant, `build-rust` (CI-01) tourne déjà sur `main3`.
- **Commit** : `5096544` — `chore(tests): go mod tidy du module de contrats (CI-02)` (poussé sur `main3`).

### 2026-12-02 — CI-02 (suite) — Quatre workflows sur `main3` et `correctifs-securite`

- **Statut** : 🟢 Corrigé (commits et push autonomes).
- **Déclencheurs** (`52f269e`) : `build-go`, `proto-contract`,
  `integration-tests` et `security-scan` tournent aussi sur `main3` et
  `correctifs-securite`. L'entrée `against:` de `proto-contract` n'existe pas
  dans `buf-action@v1` (vérifié dans son `action.yml`) : elle était ignorée.
- **Premier passage sur la branche** : `build-rust` et `integration-tests`
  verts ; **trois échecs**, tous antérieurs et restés invisibles faute de CI
  sur `main3` :
  1. **`security-scan` → VULN-01** : `govulncheck` (v1.7.0, celui du workflow)
     trouve dans `golang.org/x/net` 0.55.0 six vulnérabilités HTTP/2
     **atteignables** depuis `grpc.Server.Serve` de l'orchestrateur
     (GO-2026-6617, GO-2026-6612, GO-2026-6611, GO-2026-6610, GO-2026-6603,
     GO-2026-5026). **Corrigé** : `golang.org/x/net` 0.60.0 (avec
     `x/sys` 0.48.0 et `x/text` 0.42.0), `go mod tidy` dans `orchestrator-go`
     et `tests/` ; `govulncheck` ne signale plus aucune vulnérabilité de
     dépendance ; 14 paquets et les contrats OK. Les vulnérabilités de la
     bibliothèque standard relevées en local viennent de Go 1.27.0 sur ce
     poste ; la CI utilise la dernière 1.26.x ;
  2. **`build-go`** : couverture agrégée **67,5 %**, sous le seuil bloquant de
     70 % (règle du dépôt, non abaissée). Paquets V3 peu testés :
     `cmd/orchestrator` 39,2 %, `provision` 44,4 %. **Corrigé par des tests**
     qui vérifient des comportements réels : signalement périodique du témoin
     (`cmdTemoin` rendu testable via `lancerTemoin(ctx, args)`), provision et
     identifiants de l'application qui attendent un primaire sans rien écrire
     ni boucler, secret de l'application stable dans etcd, fichier
     `application.env` (et refus d'une apostrophe), liste des membres etcd
     (erreur sur une IP injoignable). Mesure locale avec un etcd réel, mêmes
     commandes que la CI : **72,1 %** ; `bootstrap` 69 % → 84,5 % ; tous les
     planchers par paquet tenus ;
  3. **`proto-contract`** : `buf-action@v1` exige buf ≥ 1.35.0 et le workflow
     épinglait 1.32.2 : l'étape échouait partout, `main` compris. **Corrigé** :
     buf 1.50.0, `input: proto` (le `buf.yaml` est dans `proto/`), et
     `breaking_against` explicite : commit précédent pour un push (`HEAD~1` à
     la création d'une branche), branche de base pour une pull request.
     Vérifié en local avec `bufbuild/buf:1.50.0` : lint OK, aucune rupture
     contre le commit précédent ni contre `main3` ; contre `main` (V2) :
     « had no .proto files », preuve qu'elle n'est pas une référence valable.
- **Commits** : voir ci-dessous ; le passage de la CI qui suit le push est
  consigné à la fin de cette entrée.

### 2026-12-02 — D-02b — Échéance de la licence au portail (première partie de D-02b/c)

- **Statut** : 🟡 Portail fait ; la **lecture seule** de l'application
  hébergée (D-02c, nœud) reste à faire.
- **Décision appliquée** (formulaire du 2026-12-01) : alertes à J-30 et J-7 ;
  à l'expiration, application en lecture seule, données conservées,
  écritures bloquées jusqu'au renouvellement.
- **Fichiers** : `tenants/models.py` (`Tenant.echeance_licence`),
  `tenants/api_espace.py`, `dashboard/services.py`,
  `frontend/src/types/index.ts`, `frontend/src/pages/MonEspacePage.tsx`,
  `frontend/src/pages/DashboardPage.tsx`, `tenants/tests.py`
- **Correctif** : `echeance_licence` → `etat` (`aucune`, `valide`, `j30`,
  `j7`, `expiree`), `expire_le`, `jours_restants`, avec la règle de D-02
  (`expires_at` = dernier jour valide ; une licence valide l'emporte sur une
  expirée). Espace PME : bandeau d'alerte (échéance, ou expiration avec
  explication de la lecture seule). Tableau de bord éditeur : compteurs
  « Licences à échéance » et « Licences expirées ».
- **Preuve** : `EcheanceLicenceTests` → avant : 11 erreurs (propriété
  absente) ; après : 5 tests OK (sept échéances de -1 à 90 jours et sans
  date, sans licence active, licence valide prioritaire, API de l'espace PME,
  compteurs du tableau de bord). `manage.py test` → **201 tests OK** (deux
  ordres) ; suite D 12/12 ; console `tsc -b` et `eslint` sans erreur.
- **Commit** : voir ci-dessous.

### 2026-12-02 — D-02c — Lecture seule de l'application à l'expiration

- **Statut** : 🟢 Corrigé (avec D-02b ci-dessus, la décision du 2026-12-01
  est entièrement appliquée).
- **Fichiers** : `spike/node/src/licence.rs` (nouveau), `spike/node/src/main.rs`,
  `spike/node/src/cmd/run.rs`
- **Correctif** :
  - la réponse à l'annonce donne l'état de la licence : 2xx → valide ;
    `403 {"reason": "license_expired"}` → expirée ; tout autre cas (portail
    injoignable, autre refus) → inconnu, **sans changement de mode** ;
  - au battement de cœur, le **nœud primaire**, si une application avec base
    est hébergée (`AMANE_APP_BASE`), applique l'état avec la connexion
    superutilisateur déjà utilisée pour les sauvegardes :
    `ALTER ROLE application SET default_transaction_read_only = on` puis
    fermeture des sessions de l'application ; `RESET` au renouvellement.
    Idempotent : le réglage en place est lu d'abord, rien n'est coupé s'il
    n'y a rien à changer, et un redémarrage du nœud ne perd pas l'état (le
    réglage vit dans PostgreSQL et se réplique) ;
  - journal du nœud : « Licence : expirée — application en lecture seule,
    données conservées » / « valide — écritures de l'application rétablies ».
- **Preuve** (`docs/tests/artifacts-securite/d02c-lecture-seule.txt`) : test
  d'intégration contre un **PostgreSQL 17 réel** — session ouverte fermée à
  l'expiration, lecture conservée, `INSERT` refusé (« read-only »), second
  appel sans effet, écritures rétablies au renouvellement ; test unitaire de
  lecture de la réponse (valide, expirée, `no_license`, `licence_exceeded`,
  corps illisible, 429, 500). Workspace `spike` vert (nœud 43 tests).
- **Effets de bord / limites** :
  - délai : la lecture seule s'applique au premier battement de cœur après
    l'expiration (60 s par défaut) ; le portail refuse dès le lendemain du
    dernier jour valide ;
  - une application qui forcerait explicitement
    `SET transaction_read_only = off` contournerait le blocage : le mécanisme
    ne modifie ni l'image de l'éditeur ni la propriété de sa base ;
  - la base du nœud AMANE et sa console `/amane/` restent en écriture
    (administration, sauvegardes) ;
  - la console `/amane/` n'affiche pas encore l'état de la licence ; l'espace
    PME du portail l'affiche (D-02b).
- **Commit** : voir ci-dessous.

### 2026-12-02 — CI-02 (fin) — Deuxième passage : deux causes de plus, corrigées

Deuxième passage sur la branche (`37866ee`) : `proto-contract`,
`build-rust` et `integration-tests` **verts** ; `security-scan` et
`build-go` encore en échec. Les journaux complets exigeant une
authentification GitHub, les deux étapes ont été rejouées dans un conteneur
`golang:1.26` (Linux, Go 1.26.11) avec un etcd réel, en extrayant **le
script exact** de l'étape du workflow.

- **`build-go` — défaut du workflow lui-même** : la boucle des planchers par
  paquet finissait par `awk … && { …; exit 1; }`. Quand tous les paquets
  passent, la dernière condition est fausse et laisse le code 1 : **l'étape
  échouait précisément quand tout allait bien** (simulé : code 1 avec des
  paquets à 77,6 % et 67,2 %). Corrigé en `if … then … fi` (seuil agrégé et
  planchers) ; simulation : code 0 quand tout passe, code 1 avec un paquet à
  55 %. Avec le script exact : **73,2 %**, tous les planchers tenus, code 0.
- **`security-scan` — VULN-02** : la base de vulnérabilités signalait aussi
  `google.golang.org/grpc` 1.82.1 : GO-2026-6348 (corrigée en 1.83.1) et
  GO-2026-6443, **crash du serveur gRPC** sur en-tête `authority` ou `Host`
  manquant, atteignable depuis `grpc.Server.Serve` de l'orchestrateur
  (corrigée en 1.83.2). Montée en **1.83.2** (et `genproto` associé) dans
  `orchestrator-go` et `tests/` ; `govulncheck` : aucune vulnérabilité
  atteignable dans les deux modules ; 14 paquets et contrats OK.
- **`gosec`** (étape jamais atteinte jusque-là, `govulncheck` échouant
  avant) : G702 « injection de commande » sur `syscall.Exec` dans
  `cmd/orchestrator/executer_unix.go`. **Exécution voulue** : c'est la seule
  fonction du lanceur, qui exécute la commande d'origine de l'application
  (compose généré depuis le manifeste validé, décision D-05c), en tableau
  d'arguments, sans shell. Annotée `#nosec G702` avec sa justification ;
  `gosec` : 0 problème dans les deux modules.
- **Commits** : voir ci-dessous ; résultat du passage suivant consigné après.
- **Résultat du passage sur `9311c56`** : `build-go` (couverture),
  `proto-contract`, `integration-tests`, `build-rust` (deux jobs) **verts** ;
  `govulncheck` vert dans les deux modules (VULN-02 réglée). `security-scan`
  échouait encore à l'étape `gosec` : voir l'entrée suivante.

### 2026-12-02 — CI-02 (fin) — `gosec` aveuglé par la version de Go du runner

- **Cause** (reproduite avec `golang:1.26.0`) : `gosec` charge les paquets
  avec `GOTOOLCHAIN=local` ; `go.mod` exige `go 1.26.5` ; avec une 1.26 plus
  ancienne en cache sur le runner (`go-version: '1.26'`), **aucun paquet ne
  se charge** (« go.mod requires go >= 1.26.5 ») et `gosec` sort en erreur
  avec « Issues : 0 ». `govulncheck` et les tests passaient, Go téléchargeant
  la bonne version tout seul pour eux.
- **Correctif** : `security-scan` lit la version dans `go.mod`
  (`go-version-file: orchestrator-go/go.mod`). Vérifié avec `golang:1.26.5` :
  `gosec` 0 problème dans `orchestrator-go` et `tests/`.

### 2026-12-02 — Lot 4 — S3 : décision sur les certificats, puis S3a

- **Décision** (2026-12-02) : **CA interne**. Le portail est joint par une
  IP Tailscale, sans nom de domaine : pas de certificat public possible.
  Caddy génère son autorité ; le certificat racine est distribué par les
  installeurs (téléchargés en session du portail).
- **Découpage** : S3a — les clients acceptent la CA de l'éditeur ; S3b —
  Caddy devant le portail et le relais, CA distribuée par les installeurs ;
  S3c — bascule des URL en HTTPS ; puis S5 (gunicorn, port 8000 fermé),
  console `ss-node`, WireGuard. Chaque étape est compatible avec l'existant :
  HTTP continue de fonctionner jusqu'à la bascule.
- **S3a — 🟢 fait** :
  - **nœud Rust** : `reqwest` (rustls, racines `webpki`) ignore les autorités
    du système ; nouveau module `spike/node/src/tls.rs` : `client_builder()`
    ajoute la CA de `AMANE_CA_FILE` aux racines. Branché sur les clients qui
    joignent l'éditeur ou un autre serveur : annonce au portail
    (`cmd/run.rs`), relais (`relay_client.rs`, `sauvegarde.rs`,
    `recuperation.rs`), enrôlement (`cmd/enroler.rs`). Les clients locaux
    (application, Patroni) restent en HTTP interne. Fichier défini mais
    illisible ou sans certificat → **erreur**, jamais de repli sans la CA ;
  - **orchestrateur Go** : `portail/tls.go`, `clientHTTP` — racines du
    système plus la CA de `AMANE_CA_FILE`, TLS 1.2 minimum ; CA illisible →
    chaque requête échoue avec ce motif. Branché dans `portail.Nouveau`.
    `#nosec G703` justifié (chemin fixé par la pile, pas par un client) ;
  - **tests** : Rust — client sans variable, avec la CA, CA absente ou sans
    certificat refusée (CA de test générée par `openssl`, seul le certificat
    public est versionné : `spike/node/tests-donnees/ca-de-test.pem`), et un
    test de bout en bout activé par `AMANE_TEST_HTTPS_URL` (prévu pour S3b,
    contre Caddy) ; Go — **vrai serveur TLS de test** : accepté avec sa CA,
    refusé sans (« certificate »), CA illisible ou vide refusée sans repli.
    Avant branchement : 2 échecs sur 3 ; après : `portail` 11 tests OK,
    14 paquets OK ; nœud 47 tests OK ; `gosec` 0 problème.
  - **essai de bout en bout contre un vrai Caddy** (`caddy:2.8.4`,
    `tls internal`, reverse proxy vers un petit serveur, réseau Docker
    dédié) : le test `https_avec_et_sans_la_ca_de_l_editeur` du nœud passe —
    connexion **acceptée** avec la racine de Caddy
    (`/data/caddy/pki/authorities/local/root.crt`), **refusée** sans elle.
    Banc démonté après l'essai.
- **Commits** : voir ci-dessous.

### 2026-12-02 — Lot 4 — S3b : HTTPS servi par l'éditeur, CA distribuée par les installeurs

- **Côté éditeur** :
  - service `proxy-tls` (Caddy 2.8.4, `proxy-tls/Caddyfile`) :
    `https://<hôte>/` vers nginx (console et API), `https://<hôte>:8443/` vers
    le relais ; autorité **interne** créée au premier démarrage, clé dans le
    volume `caddy_data` ; `<hôte>` = `AMANE_HOTE_TLS` (+ `localhost`) ;
  - nginx transmet le `X-Forwarded-Proto` de Caddy : Django sait que le
    client est en HTTPS (`request.is_secure()`) ;
  - le portail lit le **certificat racine** (volume monté en lecture seule,
    `AMANE_CA_RACINE`) ; un fichier qui contiendrait une clé privée ou pas
    de certificat est **refusé**, jamais distribué ;
  - limites S1 : derrière Caddy, nginx voit Caddy comme client ;
    `PROXYS_AMONT=1` fait remonter les limites à l'IP réelle (sinon tous les
    clients auraient partagé un compteur). Tant que 5173 reste ouvert
    (jusqu'à S5), un client qui le joint en direct peut fausser son adresse.
- **Côté PME** :
  - installeur téléchargé en `https://` → `SAAS_URL` en `https://`, avec la
    racine embarquée (`AMANE_CA_PEM_B64`) : Linux `curl --cacert`, Windows
    `curl.exe --cacert --ssl-no-revoke` (PowerShell 5.1 ne sait pas
    vérifier contre une autorité donnée : `Invoke-RestMethod` et
    `Invoke-WebRequest` vers le portail sont remplacés). Téléchargé en
    `http://`, il reste en HTTP : **rien ne casse** avant la bascule ;
  - `.env` → `AMANE_CA_PEM_B64` → conteneurs qui joignent l'éditeur
    (`amane-init`, `ss-node`, `amane-temoin`). Variable en base64 plutôt
    qu'un fichier monté : pas de droits de dossier à gérer sous Windows ;
  - nœud Rust et orchestrateur Go lisent `AMANE_CA_PEM_B64` en plus de
    `AMANE_CA_FILE` (même règle : invalide → erreur, jamais de repli).
- **Preuves** :
  - tests : Django 188 OK (dont `CaEditeurTests` : CA embarquée et remise à
    chaque appel curl, jamais de clé privée, HTTPS → `SAAS_URL` en https,
    variable passée aux bons conteneurs ; limites derrière Caddy) ; Go
    `portail` OK (CA en base64, invalide refusée) ; nœud 48 OK ;
    `nginx -t` OK ;
  - **bout en bout contre le vrai `Caddyfile`** (réseau Docker jetable) :
    installeurs **rendus par Django** avec la racine de Caddy, puis
    - fragment Linux exécuté (curl) : portail **et** relais acceptés avec la
      CA, portail **refusé** sans ;
    - fragment Windows exécuté par `cmd.exe` avec le `curl.exe` du système
      (Schannel) : mêmes trois résultats ;
    - nœud Rust : `https_avec_et_sans_la_ca_de_l_editeur` passe ;
    - orchestrateur Go avec `AMANE_CA_PEM_B64` : poignée TLS acceptée (404
      de l'amont factice), refusée sans (« certificate signed by unknown
      authority »).
    Banc démonté après l'essai.
- **Reste pour S3** : S3c — bascule (`RELAY_URL` en `https://…:8443`,
  cookies `Secure`, installeurs servis en HTTPS seulement), à faire au banc
  avec les images republiées (les images actuelles ignorent
  `AMANE_CA_PEM_B64` : sans republication, les conteneurs ne joindraient pas
  un portail en HTTPS). Le navigateur de l'éditeur doit importer la racine.
- **Commit** : voir ci-dessous.

### 2026-12-02 — Lot 4 — S5 : gunicorn derrière le proxy, cache partagé, port 8000 fermé

- **Décision** (formulaire du 2026-12-01) : gunicorn derrière le proxy.
- **Correctif** :
  - image du portail : `gunicorn` (3 workers `gthread` × 4 fils : un
    téléchargement d'archive occupe un fil, pas un worker) au lieu de
    `runserver` ; WhiteNoise sert les fichiers statiques de `/admin/`
    (`collectstatic` à la construction), que gunicorn ne sert pas ;
  - **cache partagé** (`DatabaseCache`, table `amane_cache`, créée par
    `createcachetable` au démarrage) : les limites S1 comptent dans un
    compteur commun à tous les workers ;
  - port 8000 publié sur **127.0.0.1** seulement : console, API et PME
    passent par nginx (5173) ou le proxy TLS (443).
- **Preuve, avant / après** (image construite, PostgreSQL 17 jetable,
  gunicorn 3 workers, 15 connexions ratées depuis une même adresse, limite
  10/min) :
  - cache mémoire par processus (ce qu'aurait donné gunicorn sans ce
    correctif) : **12** refus avant le premier blocage (jusqu'à 30 possibles
    selon la répartition entre workers) ;
  - cache partagé : **10** refus puis 429, la limite prévue ;
  - `/static/admin/css/base.css` : 200 dans les deux cas.
  Tests Django : 207 OK (cache en base sous SQLite aussi).
- **Reste** : fermer aussi 5173 au réseau une fois la console servie en
  HTTPS seulement (S3c) — c'est ce qui retire le dernier moyen de fausser
  son adresse vis-à-vis des limites (`PROXYS_AMONT`, S3b).

### 2026-12-02 — CI-02 (suite) — `govulncheck` sur la bonne version de Go

- **Constat** : après le passage à `go-version-file` (version minimale de
  `go.mod`, 1.26.5), `govulncheck` relève 4 failles de la bibliothèque
  standard (`net/http` GO-2026-6859, -6617, -6613 ; `crypto/x509`
  GO-2026-6809), corrigées en 1.26.9 à 1.26.11. Reproduit en local.
- **Analyse** : l'image de production est construite avec
  `golang:1.26-alpine`, aujourd'hui 1.26.11 : **aucune faille** avec cette
  version (vérifié). Le scan doit juger la bibliothèque réellement embarquée.
- **Correctif** : `security-scan` prend la dernière 1.26 (`1.26.x`,
  `check-latest: true`), ce qui règle aussi le cache ancien qui aveuglait
  `gosec`.

### 2026-12-02 — CI-02 (fin) — `gosec` : la vraie cause, dans le YAML

- **Constat** : sur `55b6b70`, `security-scan` échoue encore à l'étape
  `gosec`, alors que la même analyse rejouée sous Linux ne relève rien.
- **Cause** : la commande était sur deux lignes avec `\` mais sans `run: |`.
  YAML replie un scalaire simple : `\` suivi d'une espace devenait un argument
  ` -severity`, pris pour un chemin. `gosec` ignorait donc **tous** ses filtres
  et sortait en erreur sur 39 remarques de tout niveau. Les essais précédents
  retapaient la commande au lieu d'exécuter celle que YAML produit.
- **Correctif** : `run: |` ; et `-tests` pour le module `tests/`, dont `gosec`
  n'analysait aucun fichier (il saute les `_test.go` par défaut).
- **Preuve** : commande extraite du workflow par un analyseur YAML et exécutée
  dans `golang:1.26` — avant : code 1, 39 remarques ; après : code 0.
- Les 5 remarques de gravité haute écartées par le filtre de confiance ont été
  relues : deux noms de clés pris pour des secrets, trois conversions bornées.
  La lecture de l'une d'elles a révélé REP-01.

### 2026-12-02 — ED-01 — Services internes de l'éditeur liés à `127.0.0.1`

- **Correctif** : etcd, PostgreSQL, Patroni, Grafana et Prometheus publiés sur
  `127.0.0.1` ; mot de passe initial de Grafana par `GRAFANA_ADMIN_PASSWORD`.
  Les scripts, la CI et les tests passent tous par `localhost`.
- **Preuve** : `PortsDeLEditeurTests` — seuls la console (5173) et le proxy TLS
  (443, 8443, 5000) écoutent sur le réseau ; tout port ajouté sans `127.0.0.1`
  fait échouer le test.
- **Reste** : prend effet quand l'éditeur relance sa pile (`docker compose up
  -d`). Un volume Grafana existant garde son ancien mot de passe.

### 2026-12-02 — REG-01 / S4 — Registre : lecture seule, par tenant, en HTTPS

- **Correctif, effectif dès le redémarrage de la pile de l'éditeur** :
  - le registre n'est plus publié que sur `127.0.0.1:5001`, d'où l'éditeur
    publie (`publier-pile.sh`, `build-node.ps1`, `build-relay.ps1`) ;
  - le port 5000 du réseau est tenu par le proxy TLS : lecture d'un manifeste
    ou d'un blob **par digest** seulement. Ni envoi, ni suppression, ni liste
    des dépôts ou des tags. Les PME installées continuent de fonctionner.
- **Correctif, activé par `REGISTRE_TLS=True` (bascule S3c)** :
  - `https://<hôte>/v2/`, même port que la console. Pour chaque requête, le
    proxy demande l'accord du portail (`tenants/api_registre.py`) :
    identifiants = tenant + jeton d'enregistrement (donc révocables, S2b) ;
    seules sont lisibles les images de la pile et celle de l'application
    rattachée à la licence active ;
  - installeurs : autorité de l'éditeur déposée dans `certs.d`, pour ce seul
    registre — **jamais** parmi les autorités de confiance de la machine, ce
    qui donnerait à l'éditeur le pouvoir d'imiter n'importe quel site ; plus
    d'`insecure-registries` ; `docker login` par l'entrée standard, puis
    `docker logout` : le jeton ne reste pas dans la configuration de Docker.
- **Preuves** :
  - Django 218 OK, dont `AccesRegistreTests` (identifiants, isolation entre
    tenants, chemins détournés, rotation) et `RegistreTlsTests` ;
  - **bout en bout**, vrai `Caddyfile`, `registry:2`, portail sous gunicorn et
    machine de PME neuve, avec **Docker 29.10 et 27.5** : l'installeur Linux
    rendu par Django installe l'autorité, se connecte et tire les 7 images ;
    une autre PME obtient sa pile mais **403** sur l'application de la
    première, et **403** à l'envoi ; sans identifiants ou avec le jeton d'un
    autre : refus ; sans l'autorité : certificat refusé ; aucun identifiant
    restant après l'installation ;
  - ce banc a révélé que Docker 29 demande `referrers/<digest>` pour chaque
    image et abandonne sur un 403 : chemin ajouté, en lecture ;
  - Windows : fragments rendus exécutés par `cmd.exe` avec un faux `docker`
    (première installation, relance, connexion refusée, téléchargement raté).
- **Reste** :
  - activer `REGISTRE_TLS` au banc avec S3c, relancer les installeurs, puis
    fermer 5000 au réseau (`REGISTRE_HTTP=127.0.0.1:5000`). D'ici là, une
    image reste lisible en HTTP par qui connaît son digest ;
  - Windows : vérifier que Docker Desktop prend en compte
    `%USERPROFILE%\.docker\certs.d` après redémarrage (non testé ici, pour ne
    pas redémarrer le Docker du poste) ;
  - Docker Desktop 29 refuse d'envoyer vers un registre HTTP, même `localhost`
    (constaté aussi sur l'ancien port 5000) : déclarer `localhost:5001` en
    `insecure-registries` sur le poste de l'éditeur avant de publier.

### 2026-12-02 — REP-01 — Réplication : opération perdue pendant un envoi

- **Cause** : `Relay.Confirm` comparait la séquence accusée, absolue, à la
  longueur de la file, qui repart de zéro à chaque accusé complet. Dès le
  deuxième envoi, une opération ajoutée entre `Outgoing` et `Confirm` était
  retirée sans avoir été transmise ; le pair restait en retard jusqu'à
  l'opération locale suivante (les deltas portent des totaux cumulés).
- **Correctif** : la file ne retire que les deltas dont la séquence est
  couverte par l'accusé (`orchestrator-go/replication/relay.go`).
- **Preuve** : `TestRelayOperationPendantLEnvoiJamaisPerdue` — avant : échec au
  tour 2 (« à envoyer = [] ») ; après : OK, accusés ancien et maximal compris.

### 2026-12-02 — F2b — Maillage WireGuard entre les machines d'une PME

- **Constat avant** (banc, pile générée telle quelle) : depuis n'importe quelle
  machine du réseau local, `etcdctl --endpoints <IP>:2379 get --prefix /amane`
  rend, **sans aucun identifiant**, les mots de passe du superutilisateur
  PostgreSQL, de la réplication, du rôle `amane` et de pgAdmin. etcd et l'API
  Patroni circulent en clair ; la réplication PostgreSQL était déjà en TLS.
- **Correctif** (ADR-015) : `orchestrator-go/maillage`, conteneur
  `amane-maillage`. WireGuard officiel en espace utilisateur : ni module noyau,
  ni `NET_ADMIN`, ni interface sur l'hôte ; `cap_drop: ALL`, système de fichiers
  en lecture seule. La pile ne publie plus que **51820/udp** (et l'interface du
  nœud) ; etcd, PostgreSQL et Patroni annoncent des adresses du tunnel.
- **Qui peut entrer** (décision de l'utilisateur, 2026-12-02) : un **code de
  cluster** de 120 bits, créé par la première machine et saisi sur les autres.
  Les clés publiques passent par le portail (`/api/devices/maillage/`), qui ne
  connaît pas le code : il ne peut ni ajouter une machine, ni en modifier une, ni
  faire créer un second cluster à une machine qui a reçu le code.
- **Preuve après**, sur trois machines simulées (vrai portail, vrais installeurs
  Linux, deux serveurs et un témoin) :
  - 2379, 2380, 5432 et 8008 fermés sur toutes les machines ; une capture ne
    montre entre elles que de l'UDP 51820 (et l'ARP), aucune clé etcd ;
  - sans code, code mal recopié, code d'un autre cluster : refus avec le motif ;
  - perte brutale de la machine du primaire, huit fois en alternant : écritures
    reprises en **4,5 à 6,6 s**, aucune ligne validée perdue (mode LAN, même banc,
    trois fois : 4,9 à 7,2 s) ; machine revenue et synchrone en 13 à 21 s (LAN :
    11 s) ;
  - portail arrêté : une machine redémarre et se resynchronise (9 s) ;
  - conteneur du tunnel recréé à une autre adresse, pile arrêtée puis relancée,
    installeur relancé : cluster synchrone, aucune question posée ;
  - Docker Desktop : deux tunnels reliés par le relais UDP de l'hôte, après 100 s
    de repos et après redémarrage de chacun ;
  - installeur Windows : fragments rendus exécutés par `cmd.exe` avec un faux
    `docker` (première machine, code faux puis ressaisi, caractères spéciaux,
    machine enrôlée) ; l'installeur entier n'a pas été exécuté sous Windows ;
  - sortie brute : `docs/tests/artifacts-securite/f2b-maillage.txt` (registre, A-10).
- **Deux défauts trouvés par le banc, pas par les tests unitaires**, corrigés :
  - HAProxy ne gardait qu'un serveur : tous les membres ont l'adresse du tunnel
    local et ne diffèrent que par le port (`resolve-opts allow-dup-ip`) ;
  - bascule en 22 à 25 s : le tunnel local répond toujours, donc une machine
    éteinte paraissait connectée mais muette. Il interroge désormais ses pairs
    chaque seconde et, après 3 s de silence, coupe et refuse leurs connexions.
- **Compatibilité** : mode par tenant (`Tenant.maillage`), choisi à la création
  d'après `MAILLAGE_WIREGUARD` (`False` par défaut) ; les tenants existants gardent
  le leur et leur pile est inchangée. Le mode est figé tant que des machines sont
  actives, et `init` refuse un etcd créé sur une autre adresse.
- **Reste** :
  - publier l'image de l'orchestrateur, **puis** activer `MAILLAGE_WIREGUARD` ;
  - un cluster déjà installé ne passe pas au tunnel : il se réinstalle ;
  - retirer une machine volée du maillage n'est pas prévu : elle connaît le code
    et garde sa clé. Aujourd'hui, réinstaller le cluster avec un code neuf ;
  - essai sur de vraies machines, dont Docker Desktop sous Windows et Tailscale ;
  - `orchestrator-go/mesh` et `cmd/wgmesh`, première ébauche jamais déployée
    (découverte par etcd, qui doit lui-même passer dans le tunnel), sont
    remplacés par `maillage` : supprimés le 2026-12-03.

### 2026-12-02 — REST-01 — Une base restaurée était inaccessible à son application

- **Constat**, en vérifiant la sauvegarde d'un nœud sans root (F4b) :
  `ss-node restaurer` répond « Base restaurée », mais le compte `amane` reçoit
  ensuite `permission denied` sur ses propres tables. Les épreuves précédentes
  relisaient les données en superutilisateur et ne pouvaient pas le voir.
- **Cause** : `pg_restore --no-owner`, exécuté par le superutilisateur, lui
  attribue tous les objets.
- **Correctif** : option retirée (`spike/node/src/sauvegarde.rs`). L'archive porte
  les propriétaires d'origine : **les sauvegardes déjà déposées restent bonnes**,
  et restaurer de nouveau répare une base restaurée avant ce correctif.
- **Preuve** (`docs/tests/artifacts-securite/rest-01.txt`, Spilo 17, outils de
  l'image du nœud, cluster neuf puis restauration par-dessus) : avant, lecture,
  écriture et migration refusées à l'application ; après, les trois passent. Le
  nœud : 49 tests.
- **Reste** : reconstruire et publier l'image du nœud. D'ici là, après une
  restauration : `docker exec amane-postgresql psql -U postgres -d <base>` puis
  rendre chaque table à son compte (`ALTER TABLE … OWNER TO …`).

### 2026-12-02 — F4b, F3b, F1b — Pile PME sans root, jeton et secrets séparés

- **Constat avant** (image publiée en novembre, installée par les vrais
  installeurs) : etcd, PostgreSQL et `ss-node` en root avec les 14 capacités par
  défaut ; jeton d'enregistrement lisible par `ps` sur le témoin ; pgAdmin lit les
  quatre mots de passe du cluster, dont celui du superutilisateur.
- **Correctif** (ADR-013) :
  - comptes dédiés : etcd 10003, nœud 10002, PostgreSQL 101 (compte `postgres` de
    Spilo, qui sait fonctionner sans root) ; `cap_drop: ALL` et
    `no-new-privileges` partout ; système de fichiers en lecture seule pour etcd,
    l'orchestrateur, HAProxy et le témoin. Une seule exception durable : pgAdmin
    garde `NET_BIND_SERVICE`, sans quoi son binaire Python ne s'exécute pas ;
  - `amane-init` reste root **le temps de l'amorçage**, avec trois capacités, pour
    remettre à ces comptes les volumes écrits en root (`init -proprietaire`). Il ne
    suit aucun lien hors du volume (`os.Root`) ;
  - F3b : jeton par `AMANE_JETON`. F1b : pgAdmin ne voit que son mot de passe ;
  - **bascule automatique** : l'image de l'orchestrateur porte son niveau, recopié
    dans `pile.json` à la publication. Au-dessous de 2, la pile générée est
    identique à la précédente (comparée octet par octet), car une option inconnue
    arrêterait l'amorçage. Le maillage (F2b) est refusé (503) sans ce niveau ;
  - les installeurs arrêtent d'abord une pile encore en root : elle aurait pu écrire
    des fichiers de root pendant le changement de propriétaire.
- **Preuve après** (`docs/tests/artifacts-securite/f4b-moindre-privilege.txt`) :
  - trois machines **mises à jour sur place** : 1000 lignes, compteur de
    l'application et identité des nœuds intacts ; plus un conteneur durable du
    cluster en root, capacités à zéro, aucun redémarrage en boucle ;
  - bascule par perte de machine, même image : 6,9 à 10,0 s en root (12 mesures,
    médiane 7,2 s), 4,7 à 7,9 s sans root (6 mesures, médiane 6,8 s) : **pas de
    ralentissement**. La série a été interrompue, le poste manquant de mémoire ;
  - connexion à pgAdmin avec son mot de passe ; sauvegarde chiffrée puis
    restauration par le nœud sans root (REST-01 trouvé à cette occasion) ;
  - installeur Windows : le fragment ajouté, exécuté par `cmd.exe` avec un faux
    `docker` (pile en root, déjà sans root, première installation, image
    antérieure).
- **Reste** :
  - publier les images, puis relancer les installeurs des PME ;
  - pile sans root **et** maillage ensemble : vérifiés le 2026-12-03 sur trois
    machines simulées (voir cette date) ;
  - l'interruption vue par les utilisateurs pendant la mise à jour n'a pas été
    mesurée : mettre à jour un serveur à la fois, le secondaire d'abord.

### 2026-12-02 — S3c — HTTPS seul, en un réglage

- **Constat** : la bascule touchait sept réglages indépendants. En oublier un
  laissait un jeton, une session ou une sauvegarde passer en clair, sans signe.
- **Correctif** :
  - `HTTPS_SEUL=True` : le HTTP est renvoyé vers le proxy TLS, les cookies sont
    réservés au HTTPS, le registre passe en TLS et les limites de tentatives
    tiennent compte du proxy ;
  - `config/verifications.py` : avec `HTTPS_SEUL`, le portail **refuse de
    démarrer** (étape `migrate`) tant qu'un réglage du `.env` contredit la bascule,
    en disant lequel ;
  - `CONSOLE_HTTP` ferme le port 5173 au réseau, comme `REGISTRE_HTTP` pour 5000 ;
  - le niveau de `pile.json` est celui de la plus ancienne des deux images AMANE
    (orchestrateur et nœud) ; une pile demandée en HTTPS est refusée (503) si ces
    images ignorent l'autorité de l'éditeur : leurs conteneurs n'auraient joint ni le
    portail ni le relais ;
  - l'ordre des opérations est dans `.env.example` ; le lien « Admin Django » de la
    console ne pointe plus sur `localhost:8000`.
- **Preuve** (`docs/tests/artifacts-securite/s3c-https-seul.txt`) : vrai
  `Caddyfile`, vrai `nginx.conf`, gunicorn. HTTP direct sur la console et le
  portail : 301 vers l'adresse HTTPS ; API, administration, pile par jeton, registre
  (401 sans identifiants, 200 avec, 403 hors de la pile) et relais : servis en
  HTTPS ; connexion acceptée depuis la bonne origine, 403 depuis l'ancienne adresse
  HTTP et depuis un site tiers ; cookies `Secure`.
- **Reste** :
  - à activer sur le poste de l'éditeur, **après** avoir réinstallé les PME : une PME
    restée en HTTP garde son cluster mais ne joint plus le portail ;
  - la console du nœud et l'application hébergée (`http://<poste>:9001`) restent en
    HTTP sur le réseau de la PME : le choix du certificat est à trancher (section 5) ;
  - Docker Desktop sous Windows avec `certs.d` : toujours à vérifier au banc (S4).

### 2026-12-03 — S3d, étape 1 — HTTPS du nœud par une autorité propre à la PME

- **Constat** : le port 9001 ne parlait que HTTP. Outre les données de
  l'application et les mots de passe, deux pages de la console y livraient la
  DEK à qui écoute le réseau : le **code d'enrôlement** (utilisé avant le vrai
  serveur, il donne la DEK) et la **récupération** (passphrase du gérant et trois
  parts dans le même échange).
- **Correctif** (ADR-014) :
  - `autorite.rs` : autorité créée par un serveur enrôlé, clé privée chiffrée par
    la DEK et liée à l'empreinte du certificat, rangée dans la base `amane` ;
    limitée aux adresses privées et aux noms locaux (contrainte critique) ;
    certificat de serveur de 90 jours, en mémoire seulement, renouvelé seul ;
  - `ecoute.rs` : HTTP et HTTPS sur le même port. L'application reste servie dans
    les deux ; la **console entière** passe en HTTPS dès que l'autorité existe, et
    non les seules pages sensibles : un mot de passe lu en clair aurait suffi à
    ouvrir ensuite une session chiffrée. Sans certificat, la console est refusée
    (503), jamais servie en clair ;
  - sessions : cookie `Secure` au nom distinct, et une session ouverte en clair ne
    vaut rien en HTTPS ; formulaire venant d'une autre origine refusé ;
  - application : `X-Forwarded-Proto` dit le vrai schéma, et le **cookie de session
    de la console n'est plus relayé** à l'application tierce, qui le recevait
    jusqu'ici à chaque requête d'un administrateur connecté ;
  - `ss-node autorite [--recreer]` : empreinte, et remplacement volontaire.
- **Preuve** (`docs/tests/artifacts-securite/s3d-https-noeud.txt`) : 63 tests du
  nœud (14 nouveaux) ; vraie image, deux serveurs : même autorité après enrôlement,
  connexion refusée sans elle, session en clair rejouée en HTTPS refusée, base
  antérieure mise à jour, PostgreSQL suspendu, autorité illisible puis recréée.
- **Reste** :
  - étape 2 : page d'import sur les postes, empreinte dans la commande d'enrôlement,
    bouton « HTTPS seul ». **D'ici là, l'API d'enrôlement accepte encore HTTP** : le
    code y circule en clair ;
  - étape 3 : liens du portail (faite le même jour, voir plus bas), essai sur plusieurs machines ;
  - respect de la contrainte de noms par les navigateurs : vérifié avec rustls
    seulement ;
  - le nom nu d'une machine (`https://pc-compta:9001`) n'est pas certifiable :
    utiliser l'adresse IP ou `pc-compta.local` ;
  - **APP-01**, découvert pendant ce travail : corrigé à l'étape 2.

### 2026-12-03 — S3d, étape 2, et APP-01 — Import sur les postes, « HTTPS seul », console sur son port

- **APP-01, constat rejoué** : dans un vrai Chromium, un administrateur connecté à la
  console ouvre l'application hébergée ; un script de celle-ci demande un code
  d'enrôlement à la console et le **lit**. Avec ce code, l'éditeur tiers reçoit la DEK.
- **Correctif APP-01** :
  - la console a son port, `CONSOLE_PORT` (9002) : une autre origine pour le
    navigateur. Le port de l'application ne fait plus que renvoyer `/amane` ;
  - un formulaire venant d'une autre origine est refusé (403) : les cookies, eux, ne
    sont pas séparés par port. La console refuse aussi d'être affichée dans un cadre ;
  - sans `CONSOLE_PORT` (pile pas encore régénérée), la console reste sur le port de
    l'application plutôt que de devenir injoignable : **APP-01 y reste ouvert** jusqu'à
    la réinstallation.
- **Enrôlement** : la commande affichée porte l'adresse et l'**empreinte de l'autorité**.
  Le nouveau serveur vérifie l'empreinte, puis n'envoie le code qu'à un serveur
  certifié par cette autorité, en HTTPS seulement. Un faux serveur qui recopie le
  certificat public n'obtient pas le code.
- **Postes** : page publique `/amane/certificat` (téléchargement, vérification de
  l'empreinte, installation par système).
- **« HTTPS seul »** : page « HTTPS » de la console, réglage du cluster dans la base,
  suivi par les autres serveurs en une minute au plus ; un serveur non enrôlé n'affiche
  que « Serveur à enrôler ». Réglage pas encore lu au démarrage : rien n'est servi en
  clair.
- **Défaut de l'étape 1 corrigé** : la table de l'autorité n'était créée qu'au
  démarrage ; primaire absent à cet instant, la console restait refusée jusqu'au
  redémarrage du nœud. La création est maintenant réessayée.
- **Preuve** (`docs/tests/artifacts-securite/s3d-navigateur.txt`) : attaque réussie sur
  l'ancien montage, bloquée sur le nouveau ; alerte avant import, aucune après ;
  bouton « HTTPS seul » ; commande d'enrôlement jouée telle qu'affichée. Autorité
  volée : Chromium accepte `pc-compta.local` et refuse `banque.example.com`.
- **Reste** :
  - étape 3 : lien « ouvrir » du portail (`http://` aujourd'hui ; fait à l'étape 3) ;
  - essai sur plusieurs vraies machines, dont Windows ;
  - publier l'image du nœud, puis relancer les installeurs (port 9002 au pare-feu) ;
  - Firefox, Edge, Safari et mobiles : instructions d'import écrites, non essayées ;
  - pendant la transition, l'application en HTTP reste lisible et modifiable sur le
    réseau, jusqu'à « HTTPS seul ».

### 2026-12-03 — S3d, étape 3 — Les liens du portail suivent le HTTPS de chaque serveur

- **Constat** : « Lancer le logiciel » ouvrait toujours `http://`, même sous « HTTPS
  seul » : la première requête partait en clair avant d'être renvoyée.
- **Correctif** :
  - le nœud annonce `etat_https` (`transition`, `seul`, `a_enroler`, `erreur`) et
    `console_port` à chaque battement de cœur ; le portail les enregistre
    (`devices/0012`) et refuse toute autre valeur ;
  - « Mon espace » : lien en `https://` sous « HTTPS seul » seulement (avant, un poste
    sans certificat verrait une alerte) ; liens « préparer ce poste » et « Console
    d'administration » ; pastille d'état, aussi sur la page des machines de l'éditeur ;
  - **ni le certificat de l'autorité ni son empreinte ne passent par le portail** :
    l'éditeur ne doit pas pouvoir en faire accepter une autre aux postes ;
  - nœud ancien ou témoin : rien d'annoncé, le lien reste en `http://`.
- **Défaut trouvé par l'essai et corrigé** : le nœud répondait 404 à `/amane/` (barre
  finale), adresse pourtant donnée par la documentation et par le renvoi du port 9001.
- **Preuve** (`docs/tests/artifacts-securite/s3d-portail.txt`) : vrai portail, deux
  nœuds, Chromium ; liens cliqués avant et après l'import, puis « HTTPS seul » activé
  sur un serveur et suivi par l'autre ; serveur 1 arrêté, le serveur 2 sert toujours
  l'application en HTTPS.
- **Reste pour S3d** : publier l'image du nœud, reconstruire le portail (une migration),
  relancer les installeurs ; essai sur de vraies machines, dont Windows ; autres
  navigateurs.

### 2026-12-03 — F2b (suite) — Ancien tunnel `mesh` et `wgmesh` supprimés

- `orchestrator-go/mesh` et `cmd/wgmesh` (742 lignes) : première ébauche, jamais
  déployée, remplacée par `maillage` (ADR-015). Seul `wgmesh` utilisait `mesh`, et rien
  n'utilisait `wgmesh`, absent de l'image de l'orchestrateur.
- CI : `maillage` remplace `mesh` dans les planchers de couverture ; il n'en avait pas.
- **Vérifié** (Go 1.26.5, etcd 3.5.5 réel) : `go build`, `go vet`, 14 paquets réussis,
  contrats réussis, `go.mod` inchangé ; couverture 76,9 % avant, 77,7 % après.

### 2026-12-03 — F2b et F4b — Pile sans root et maillage, ensemble

Trois machines simulées, vrais installeurs Linux, images de la branche. Preuve :
`docs/tests/artifacts-securite/c-sans-root-maillage.txt`.

- **Défauts trouvés et corrigés** :
  - **perte d'une réplique : écritures bloquées 18 à 20 s** à travers le tunnel. Il ne
    coupait que les connexions ouvertes *vers* la machine perdue, pas celles *venues*
    d'elle ; PostgreSQL attendait donc une réplique synchrone disparue. Il coupe
    maintenant les deux (`maillage/tunnel.go`) : **3,7 à 4,7 s** (4 essais). Test
    `TestMachinePerdueCoupeSesConnexionsEntrantes`, en échec avant le correctif ;
  - **code de cluster absent ou faux** : relancer l'installeur avec le bon code échouait
    encore, le tunnel refusé redémarrant en boucle. Il est retiré avant la saisie (Linux
    et Windows) ;
  - **installeur Linux** arrêté à l'étape 3 si `/etc/docker` n'existe pas.
- **Vérifié** :
  - aucun conteneur de la pile en root, aucune capacité effective,
    `no-new-privileges` ; l'application tierce garde le compte de son image (F4) ;
  - entre les machines, 8 269 paquets capturés : rien hors 51820/udp et ARP, aucune
    donnée ni aucun mot de passe en clair ; ports TCP ouverts : 9001 et 9002 seulement ;
  - six pertes brutales du primaire : écriture reprise en 5,6 à 7,6 s, aucune ligne
    perdue, application servie en HTTPS par le survivant ;
  - témoin perdu sans effet sur les écritures ; machine redémarrée sans portail,
    registre ni relais ; installeur relancé sans redemander le code ;
  - enrôlement par empreinte, « HTTPS seul » sur les deux serveurs, pgAdmin, sauvegarde
    chiffrée puis restauration lancées depuis la réplique.
- **Reste** :
  - **sans tunnel (mode par défaut), une réplique débranchée du réseau bloque les
    écritures 19 à 20 s** : même attente, que le tunnel ne peut pas couper. Essai avec
    `wal_sender_timeout` à 5 s au lieu de 60 s : 4,6 à 4,7 s. Réglage **non appliqué**,
    à décider (§ 5). Une machine arrêtée proprement vue du réseau ne bloque que 0,3 s ;
  - sans tunnel, la première réplique a mis 226 s à devenir synchrone, contre 35 s avec
    le tunnel ; mesuré une seule fois, cause non cherchée ;
  - correctif Windows non exécuté sur une vraie machine ; rien n'a été essayé sur de
    vraies machines ; images à publier.

---

## 5. Points à arbitrer

| ID | Question | Recommandation | Décision |
|---|---|---|---|
| A-09 | Protection du code de l'éditeur tiers face à la PME | Voir la note ci-dessous | **Tranché (formulaire du 2026-12-01)** : protection par le contrat, licence liée au nœud comme frein (option 1) |
| D-05c | Faut-il filtrer le contenu de `commande` et `hooks.pre_start` (`sh -c …`) ? | Non : l'image appartient à l'éditeur tiers, qui peut déjà y mettre ce qu'il veut, et le réseau `internal` bloque la sortie. Un filtre casserait des applications légitimes sans gain réel — `ha-lab/app-multi` démarre justement par `/bin/sh -c` | **Validé le 2026-12-01** : pas de filtrage |
| D-02b | Délai de grâce à l'expiration d'une licence ? | Refus immédiat au prochain heartbeat, avec alerte au portail J-30 / J-7 | **Tranché (formulaire du 2026-12-01)** : refus immédiat de nouvelles machines, alertes au portail à J-30 et J-7 ; à l'expiration, accès en **lecture seule** pour ne pas perdre les données, nouvelles écritures bloquées jusqu'au renouvellement (commentaire) |
| D-02c | Que doit faire un cluster déjà en service dont la licence expire ? | Aujourd'hui il continue de tourner (le nœud absorbe le refus) : la PME garde l'accès à ses données. Recommandé : le garder, et l'afficher au portail et dans la console `/amane/` | **Tranché (formulaire du 2026-12-01)** : passage de l'application hébergée en **lecture seule** (pas la recommandation) |
| R-01 | 401 ou 403 pour un jeton valide d'un autre tenant ? | Garder 401 et amender le plan : le relais ne sait pas à quel tenant appartient un jeton, et 403 révélerait l'existence de la ressource | **Tranché (formulaire du 2026-12-01)** : garder 401, plan de tests amendé |
| F4b | Imposer un uid non root à l'application tierce ? | Non par défaut (casse des images) ; `cap_drop: [ALL]` + `no-new-privileges` systématiques, `user:` optionnel dans le manifeste | **Tranché (formulaire du 2026-12-01)** : services du cluster en moindre privilège à la prochaine séance de banc |
| F6 | Comment protéger l'AK au repos ? | Exiger le chiffrement de disque (bloquant à l'installation, pas seulement remonté) ; TPM plus tard | **Tranché (formulaire du 2026-12-01)** : garder l'avertissement actuel, sans bloquer l'installation (pas la recommandation) |
| C-05 | Trame tronquée en fin de journal : erreur ou réparation automatique ? | Erreur par défaut + réparation explicite au démarrage du nœud, journalisée | Appliqué le 2026-12-01 (recommandation) |
| S3 | TLS : reverse proxy, TLS natif ou maillage WireGuard ? | Reverse proxy pour le portail et le relais ; certificat auto-signé pour la console ; WireGuard pour le cluster | **Tranché (formulaire du 2026-12-01)** : proxy TLS pour le portail et le relais, certificat auto-signé pour la console ss-node, WireGuard pour le cluster ; **S5** : gunicorn derrière le proxy TLS, port 8000 non publié, cache partagé pour les limites |
| S3-CA | Source des certificats TLS (le portail n'a pas de nom de domaine, IP Tailscale) | CA interne : Caddy génère son autorité, le certificat racine est distribué par les installeurs | **Tranché le 2026-12-02** : CA interne |
| CI-02 | Quelle référence pour `buf breaking` sur `main3` ? | Son propre historique (`.git#branch=main3`) ou un tag de version V3 ; puis étendre `build-go`, `proto-contract`, `security-scan` et `integration-tests` à `main3` | **Tranché (formulaire du 2026-12-01)** : comparer à l'historique de `main3` (`.git#branch=main3`), puis étendre les quatre workflows |
| F3b | Quand basculer le gabarit de `-jeton=` vers `AMANE_JETON` ? | À la prochaine publication des images de la pile (`scripts/publier-pile.sh`), dans le même mouvement que la mise à jour du portail : image d'abord, portail ensuite | **Tranché (formulaire du 2026-12-01)** : à la prochaine publication de la pile (image d'abord, puis gabarit et portail) |
| F2b | Filtrage par source sous Linux (ports publiés par Docker) | Règles dans la chaîne `DOCKER-USER` (seule chaîne que Docker laisse à l'administrateur), posées par l'installeur et rejouées au démarrage par le service `amane-pme` : ports 2379, 2380, 5432, 8008 acceptés depuis le sous-réseau de `NODE_IP` (et `100.64.0.0/10`), refusés sinon. À valider sur une machine Linux du banc avant diffusion. Alternative : attendre le maillage WireGuard du lot 4 et ne publier ces ports que sur l'interface WireGuard | **Option 2 validée le 2026-12-01** : pas de règles iptables ; le lot 4 commence par le maillage WireGuard, et les ports du cluster ne seront publiés que sur l'interface WireGuard |
| F2b | Sans tunnel, réplique débranchée : écritures bloquées 19 à 20 s | `wal_sender_timeout: 5s` dans la configuration Patroni (4,7 s mesurés). Risque : sur une liaison lente ou instable, la réplique serait déconnectée plus souvent ; clusters installés : `patronictl edit-config` |
| S3-nœud | Quel certificat pour la console du nœud et l'application hébergée, jointes par les employés en `http://<poste>:9001` ? | Autorité propre à la PME, créée par son premier serveur et transmise aux autres, à importer une fois sur chaque poste. Un certificat auto-signé afficherait une alerte à chaque employé et l'habituerait à l'ignorer ; l'autorité de l'éditeur lui donnerait le pouvoir de se faire passer pour le serveur de la PME | **Tranché le 2026-12-03** : autorité propre à la PME ; « HTTPS seul » activé par l'administrateur de la PME ; un serveur non enrôlé n'affiche alors que « serveur à enrôler » |
| APP-01 | Comment séparer la console du nœud de l'application hébergée, servies sur la même origine ? | Console sur son propre port : une autre origine pour le navigateur, donc plus de lecture ni d'action possible depuis l'application. Coût : un port de plus à ouvrir et de nouvelles adresses pour `/amane/` | **Tranché le 2026-12-03** : console sur son propre port (9002) |

### Note A-09 — Protection du code de l'éditeur tiers

Constat (`docs/tests/SOUVERAINETE.md`, § C) : la PME est administratrice de
ses machines. Avec `docker save`, extraction des couches et `strings`, elle
récupère en moins d'une minute le binaire de l'application hébergée, sa
logique visible (requêtes SQL, routes) et ses variables d'environnement, et
peut l'exécuter hors d'AMANE.

Le conflit est structurel : AMANE promet que **les données ne quittent pas la
PME**, ce qui impose que **le code s'exécute chez la PME** ; or tout code
exécuté sur une machine que l'on contrôle est lisible par son propriétaire.
Les options :

| Option | Protège le code ? | Garde la souveraineté ? | Coût |
|---|---|---|---|
| Accepter et protéger par le contrat (licence, CGV, support) | Juridiquement | Oui | Faible |
| Licence liée au nœud (actuel) | Freine la copie, pas la lecture | Oui | Faible |
| Obfuscation | Ralentit seulement | Oui | Faible |
| Image chiffrée, déchiffrée au lancement | Contre le vol « à froid » uniquement | Oui | Élevé |
| TPM / informatique confidentielle (SGX, SEV) | Oui, contre un hôte non compromis matériellement | Oui | Très élevé, dépend du matériel |
| Exécution chez l'éditeur | Oui | **Non** | Élevé, contraire au modèle |

Décision attendue : quelle promesse AMANE fait-elle aux éditeurs tiers ?
