# Accès aux interfaces — AMANE V3

Toutes les interfaces du projet, côté **éditeur** comme côté **PME**, avec leur URL exacte, qui a le droit d'y entrer et d'où elles viennent dans le code.

Les URL sont données pour un poste de développement (`localhost`). Sur le banc de test, remplacer par l'IP de la machine.

> La console React est le **seul frontend** de l'éditeur. Django ne sert que l'**API REST** (`/api/…`) et son **administration** (`/admin/`) : la console HTML Django a été retirée en V3.

---

## 1. Démarrage

### Poste de développement

```bash
docker compose up -d                       # etcd + Patroni + backend + frontend + monitoring
```

ou, hors conteneur :

```powershell
.\env\Scripts\python.exe manage.py runserver 0.0.0.0:8000
cd frontend ; npm run dev                  # console React sur :5173
```

Un `.env` est **obligatoire** à la racine (voir `.env.example`), en UTF-8 **sans BOM**. Il porte aussi `FRONTEND_ORIGINS` : les origines autorisées à appeler l'API avec les cookies de session.

### Machine PME

Rien à copier à la main : la PME télécharge depuis son espace (`/bienvenue`) l'installeur de chaque machine, **serveur** ou **témoin**, pour Linux (`.sh`) ou Windows (`.bat`). L'installeur vérifie Docker, détecte l'adresse de la machine et le chiffrement du disque, écrit le `.env` et lance la pile générée par le portail (`templates/tenants/docker-compose.yml.tmpl`, `docker-compose-temoin.yml.tmpl`).

Les serveurs après le premier démarrent **sans DEK** : un administrateur les enrôle (section 5.3).

---

## 2. Vue d'ensemble des ports

### Portail éditeur

| Port | Service | Qui l'utilise |
| :--- | :--- | :--- |
| **443** | **Console et API en HTTPS** (`proxy-tls`, Caddy, autorité interne, S3b) | Éditeur et PME |
| **8443** | Relais en HTTPS (`proxy-tls` devant `ss-relay`) | Nœuds PME |
| **5173** | **Console React — le frontend de l'éditeur** | Éditeur et PME |
| **8000** | Django (gunicorn) — API REST + `/admin/`, **127.0.0.1 seulement** (S5) : on passe par 443 ou 5173 | Diagnostic local |
| **443** `/v2/` | Registre d'images en HTTPS, identifiants du tenant, lecture seule (`REGISTRE_TLS`, REG-01) | Machines PME |
| **5000** | Registre d'images en HTTP, **lecture seule et par digest** (transition) | Machines PME installées avant `REGISTRE_TLS` |
| **5001** | Registre d'images, **publication** — `127.0.0.1` seulement | Éditeur (`scripts/publier-pile.sh`, `spike/build-node.ps1`) |
| **8080** | Relais zero-knowledge (`ss-relay`) — API seule | Nœuds PME, console éditeur |
| **3000** | Grafana — `127.0.0.1` seulement (ED-01) | Éditeur |
| **9090** | Prometheus — `127.0.0.1` seulement | Éditeur |
| **2379, 5432-5434, 8008-8009** | etcd, PostgreSQL et Patroni du portail — `127.0.0.1` seulement | Diagnostic local |

HTTPS (S3b) : `proxy-tls` (Caddy) crée une autorité de certification interne
au premier démarrage ; `AMANE_HOTE_TLS` (`.env` de l'éditeur) est l'IP par
laquelle les PME joignent l'éditeur, que porte le certificat. Les installeurs
téléchargés en `https://` embarquent le certificat racine (public) et
joignent le portail en HTTPS. `HTTPS_SEUL=True` (S3c) renvoie tout le HTTP vers
le HTTPS ; fermer alors au réseau 5173 (`CONSOLE_HTTP=127.0.0.1:5173`), 5000
(`REGISTRE_HTTP=127.0.0.1:5000`) et 8080 (relais, pare-feu de son hôte). Ordre
des opérations : `.env.example`, « Bascule HTTPS ». Le navigateur de l'éditeur signale une
autorité inconnue tant que ce certificat racine n'est pas importé :
`docker compose exec proxy-tls cat /data/caddy/pki/authorities/local/root.crt`.

### Machine PME (pile générée)

| Port | Service | Qui l'utilise |
| :--- | :--- | :--- |
| **9001** | `ss-node` : application hébergée à la racine, console AMANE sous `/amane/` (`WEB_PORT`) | Utilisateurs et administrateurs de la PME |
| **5050** | pgAdmin — désactivé par défaut, `127.0.0.1` seulement (profil `outils`) | Administrateur PME, sur le serveur lui-même |
| **51820/udp** | Tunnel WireGuard entre les machines (`amane-maillage`, F2b) — tenants avec maillage, témoin compris | Machines du cluster |
| **5432** | PostgreSQL (Patroni) — tenants **sans** maillage | Réplication entre serveurs, outils DBA |
| **8008** | API REST Patroni — tenants **sans** maillage | Orchestrateur, nœud, exploitation |
| **2379 / 2380** | etcd (client / pairs) — aussi sur le témoin ; tenants **sans** maillage | Orchestrateurs, Patroni |

HAProxy (`amane-haproxy:5000`) n'est pas publié : il n'est joint que depuis la pile.

Avec le maillage, etcd, PostgreSQL et Patroni ne sont joignables que dans le tunnel.
Pour les consulter, passer par un conteneur de la machine, par exemple
`docker exec amane-postgresql patronictl list`. Le code de cluster, à saisir sur
chaque nouvelle machine, se relit par
`docker exec amane-maillage orchestrator maillage -afficher-code`.

---

## 3. Console React — `http://localhost:5173`

Point d'entrée unique. L'authentification est celle de Django (session + cookie CSRF) : les comptes sont les mêmes que ceux de `/admin/`.

Après connexion, la destination dépend du rôle : un compte **éditeur** (staff) arrive sur `/`, un compte **PME** (rattaché à un tenant) sur `/mon-espace`. Une route de l'autre rôle renvoie vers sa propre page d'accueil.

### 3.1 Pages publiques

| Page | URL |
| :--- | :--- |
| Connexion | `/login` |
| Inscription d'une PME | `/register` |

### 3.2 Espace éditeur (rôle `editor`)

| Page | URL |
| :--- | :--- |
| **Console** (tableau de bord) | `/` |
| Tenants | `/tenants` |
| Créer un tenant | `/tenants/nouveau` |
| Fiche d'un tenant | `/tenants/:id` |
| Modifier un tenant | `/tenants/:id/modifier` |
| Licences (dont l'application hébergée) | `/licenses` |
| **Applications hébergées** (catalogue, validation, retrait) | `/applications` |
| Appareils | `/devices` |
| Clusters | `/clusters` |
| Relais | `/relay` |
| Déploiement (image du nœud) | `/deploiement` |
| Architecture | `/architecture` |

### 3.3 Espace PME (rôle `tenant`)

| Page | URL |
| :--- | :--- |
| **Mon espace** (machines, alertes, application hébergée) | `/mon-espace` |
| Installation | `/bienvenue` |

Les téléchargements (pile, installeurs serveur et témoin) se font depuis `/bienvenue` par de vrais liens de navigation, pour que le cookie de session accompagne la requête.

Les liens directs et le rafraîchissement (F5) fonctionnent sur toutes ces routes, y compris dans le conteneur : `frontend/nginx.conf` renvoie `index.html` en dernier recours.

---

## 4. API Django — `http://localhost:8000/api`

Authentification par **session + CSRF**. Toute écriture exige l'en-tête `X-CSRFToken` ; le cookie s'obtient via `GET /api/auth/csrf/`. Le détail des formes est dans [`CONTRAT-API.md`](CONTRAT-API.md).

### 4.1 Authentification

| Méthode | URL | Accès |
| :--- | :--- | :--- |
| GET | `/api/auth/csrf/` | public — pose le cookie `csrftoken` |
| POST | `/api/auth/login/` | public — `{username, password}` |
| POST | `/api/auth/logout/` | connecté |
| GET | `/api/auth/me/` | public — `401` si anonyme |
| POST | `/api/auth/register/` | public — crée compte + tenant + licence d'essai |

### 4.2 Espace éditeur (staff — `403` sinon)

| Méthode | URL |
| :--- | :--- |
| GET | `/api/dashboard/stats/` |
| GET | `/api/clusters/` |
| GET | `/api/relay/status/` |
| GET | `/api/node-image/` · `/api/node-image/download/` |
| POST | `/api/devices/<uuid>/toggle/` |
| POST | `/api/applications/<uuid>/valider/` · `/api/applications/<uuid>/retirer/` |
| CRUD | `/api/tenants/` · `/api/licenses/` · `/api/devices/` · `/api/applications/` |

### 4.3 Espace PME (compte rattaché à un tenant — `403` sinon)

| Méthode | URL |
| :--- | :--- |
| GET | `/api/tenants/me/` |
| GET | `/api/tenants/me/onboarding/` |
| GET | `/api/tenants/me/download/compose/?type=serveur\|temoin` |
| GET | `/api/tenants/me/download/installer/linux\|windows/?type=serveur\|temoin` |

### 4.4 Endpoints publics des machines PME

**Ils doivent rester accessibles sans session** — une machine qui s'installe ou démarre n'en a pas. L'authentification est le jeton d'enregistrement du tenant :

| Méthode | URL | Rôle |
| :--- | :--- | :--- |
| POST | `/api/devices/register/` | Annonce d'un nœud ou d'un témoin (`tenant_token` + `installation_id`, états V3) |
| POST | `/api/devices/amorcage/` | Fonder ou rejoindre le cluster, avant le premier démarrage d'etcd (ADR-012) |
| GET | `/api/devices/cluster-status/?token=<REGISTRATION_TOKEN>` | Pairs du cluster ; `400` sans `token` |
| GET | `/api/tenants/pme/compose/?token=…&type=serveur\|temoin` | Pile de la machine, appelée par l'installeur |
| GET | `/api/node-image/telecharger/?token=…` | Image du nœud pour une installation hors ligne |

### 4.5 Administration Django

`http://localhost:8000/admin/` — superuser. Seule interface HTML servie par Django.

---

## 5. Machine PME — `ss-node` (application : port 9001 ; console : port 9002)

Servi par le binaire Rust `ss-node` (`spike/node/src/web.rs`), sur **chaque serveur** : l'application hébergée joint toujours le primaire par HAProxy, quel que soit le serveur par lequel on entre.

### 5.1 Application hébergée — `/`

`http://<IP_PME>:9001` ou `https://<IP_PME>:9001` (HTTPS seulement, si l'administrateur a activé « HTTPS seul »). La racine relaie l'application du SaaS externe (`amane-application`), avec ses propres comptes et son propre login. Sans application, la racine renvoie vers `/amane`.

### 5.2 Console AMANE — `https://<IP_PME>:9002/amane/`

Elle a son propre port pour que les scripts de l'application tierce ne puissent pas l'atteindre (APP-01) ; `/amane` sur le port 9001 y renvoie. Pile installée avant S3d : la console reste sur 9001 jusqu'à ce que l'installeur soit relancé.

| Page | URL | Accès |
| :--- | :--- | :--- |
| Connexion | `/amane/login` | public |
| Déconnexion | `/amane/logout` (POST) | connecté |
| Accueil (état de l'application hébergée) | `/amane/` | connecté |
| Administration, état du cluster (Patroni) | `/amane/admin` | administrateur |
| **Enrôlement** d'un serveur | `/amane/admin/enrolement` | administrateur |
| **Récupération** des données : passphrase du gérant, trois feuilles à imprimer, report consigné (ADR-010). Le premier login administrateur y mène tant qu'elle n'est ni configurée ni reportée | `/amane/admin/recuperation` | administrateur |
| **HTTPS** : empreinte de l'autorité, adresse d'import à donner aux postes, « HTTPS seul » | `/amane/admin/https` | administrateur |
| **Import de l'autorité** sur un poste (HTTP ou HTTPS) ; fichier : `/amane/autorite.crt` | `/amane/certificat` | public |
| Utilisateurs | `/amane/admin/utilisateurs` (+ `nouveau`, `<id>/toggle`, `<id>/mdp`) | administrateur |
| API d'enrôlement | `/amane/api/enrolement` (POST) | authentifiée par le seul code à usage unique |

La console n'est servie qu'en **HTTPS** dès que la PME a son autorité (ADR-014) : `http://` y est redirigé. Tant que l'autorité n'est pas importée sur le poste, le navigateur affiche une alerte ; comparer l'empreinte du certificat « AMANE - … » avec celle de `ss-node autorite`. L'application hébergée répond en HTTP et en HTTPS. Un serveur non enrôlé ne sert pas la console.

Le mot de passe `admin` de la console est affiché **une seule fois**, au premier démarrage du nœud :

```bash
docker logs ss-node | grep -A5 "PREMIER DÉMARRAGE"
```

### 5.3 Commandes d'administration du nœud

| Commande | Effet |
| :--- | :--- |
| `docker exec ss-node ss-node enroler --depuis https://<serveur enrôlé>:9002 --empreinte <empreinte> --code <code>` | Reçoit la DEK, scellée pour la clé de cette machine (commande complète affichée par `/amane/admin/enrolement`), puis `docker restart ss-node` |
| `docker exec ss-node ss-node sauvegarder` | Sauvegarde immédiate des bases, chiffrée, sur le relais |
| `docker exec ss-node ss-node restaurer --base amane\|application --jour 1..7` | Restauration depuis le relais (1 = lundi) |
| `docker exec -it ss-node ss-node recuperer [--bloc]` | Après la perte de tous les serveurs : reconstitue la DEK avec la passphrase du gérant et deux parts papier sur trois (blob lu sur le relais, ou bloc imprimé avec `--bloc`), puis `docker restart ss-node` et `restaurer` |
| `docker exec ss-node ss-node autorite [--recreer]` | Affiche l'empreinte de l'autorité HTTPS de la PME et dit si cette machine peut s'en servir ; `--recreer` la remplace (chaque poste doit alors importer la nouvelle) |
| `docker exec ss-node ss-node adduser --username … --name … --role admin\|employee --password …` | Compte de la console |

### 5.4 pgAdmin — `http://127.0.0.1:5050`, sur le serveur

Désactivé par défaut et jamais ouvert au réseau (F1, `BUGS_ET_CORRECTIFS_SECURITE.md`). Sur le serveur, dans le dossier d'installation (`/opt/amane-pme` ou `%PROGRAMDATA%\Amane\PME`) :

```bash
docker compose --profile outils up -d pgadmin   # puis http://127.0.0.1:5050 depuis cette machine
docker compose stop pgadmin                     # après usage
```

Depuis un autre poste : tunnel SSH (`ssh -L 5050:127.0.0.1:5050 <serveur>`). Connexion obligatoire : identifiant affiché dans l'espace PME, mot de passe généré sur le réseau de la PME et affiché en fin d'installation — le portail ne le connaît pas. Les données y apparaissent en clair, **à l'intérieur du périmètre souverain**.

---

## 6. Relais zero-knowledge (`http://localhost:8080`)

Aucune page web — API seulement. Le relais ne voit jamais de clair.

| Endpoint | Méthode |
| :--- | :--- |
| `/health` | GET |
| `/api/nodes/announce` | POST (jeton du tenant) |
| `/api/nodes` | GET (jeton du tenant) |
| `/api/blobs/<tenant_id>/<clé>` | GET · PUT · DELETE (jeton du tenant) |

Le jeton d'un tenant (en-tête `x-relay-token`) est `HMAC-SHA256(RELAY_SECRET, "amane-relais/v1/<tenant>")`, calculé par le portail et remis à la pile serveur (`RELAY_AUTH_TOKEN`) ; le relais le recalcule, sans base (ADR-011). Le relais et le portail partagent `RELAY_SECRET` ; sans lui, le relais refuse de démarrer, sauf `RELAY_SANS_AUTHENTIFICATION=1` (laboratoire). `/health` indique `authentification: true|false`.

À consulter depuis la page **`/relay`** de la console React.

---

## 7. Exploitation et supervision

| Interface | URL | Identifiants |
| :--- | :--- | :--- |
| Grafana | http://localhost:3000 | `admin` / `GRAFANA_ADMIN_PASSWORD` du `.env` (défaut `admin`) |
| Prometheus | http://localhost:9090 | aucun |
| Patroni (développement) | http://localhost:8008/patroni · http://localhost:8009/patroni | aucun |
| Patroni (machine PME) | `http://<IP_PME>:8008/cluster` | aucun |

---

## 8. Si une interface ne répond pas

- **`SECRET_KEY not found`** au lancement de Django : `.env` absent, ou écrit **avec un BOM** — `decouple` ne voit alors pas la première clé.
- **`password authentication failed` sur `localhost:5432`** : un PostgreSQL natif Windows occupe le port et répond à la place du conteneur. Utiliser `DB_PORT=5434`.
- **Console React : erreur CORS ou déconnexion immédiate** : l'origine du navigateur n'est pas dans `FRONTEND_ORIGINS`. `CORS_ALLOW_ALL_ORIGINS` est incompatible avec les cookies de session.
- **Écriture rejetée en 403 depuis React** : cookie CSRF absent. `GET /api/auth/csrf/` doit précéder la première écriture.
- **Pile non téléchargeable (503)** : les images de la pile ne sont pas publiées — `bash scripts/publier-pile.sh`.
- **`server gave HTTP response to HTTPS client` en publiant** : Docker refuse un registre HTTP, même local (Docker Desktop 29). Ajouter `"insecure-registries": ["localhost:5001"]` à sa configuration (*Settings → Docker Engine*) et le redémarrer.
- **Validation d'une application refusée (409)** : son image n'est pas dans le registre, sous ce digest.
- **Machines Windows injoignables entre elles** : pare-feu — `scripts/ouvrir-pare-feu-lan.ps1`.
- **« Sauvegardes : DEK absente »** dans les journaux du nœud : le serveur n'est pas enrôlé (section 5.3).
