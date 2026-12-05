# Fiche test V3 — listmonk (newsletter) hébergé par AMANE

Objectif de la séance : faire tourner une application tierce, **listmonk** (gestion de newsletters, image publique de Docker Hub), sans la modifier, sur le cluster d'une PME orchestré par AMANE. Le parcours couvre l'ajout au catalogue, le rattachement à la licence, l'installation de deux serveurs et d'un témoin, l'enrôlement, l'accès à l'interface par le nœud AMANE, la bascule, et une sauvegarde chiffrée sur le relais.

Fiche établie le 2026-11-05, pour la V3 poussée sur `main3` (étapes 1 à 10). Elle s'appuie sur le journal `docs/refonte-v3/AMANE-Refonte-V3.md` (annexe « Validation sur le banc »).

---

## 0. Le banc du jour

Adresses relevées par `tailscale status` le 2026-11-05. **Les relever de nouveau en début de séance** : si l'adresse de l'éditeur change, `RELAY_URL` du `.env` du portail doit suivre (voir § 1).

| Machine | Adresse Tailscale | Système | Rôle dans l'essai |
|---|---|---|---|
| siradiou | `100.64.0.6` | Windows | **Éditeur** : portail (`:8000`, console `:5173`), registre (`:5000`), relais (`:8080`) |
| jose | `100.64.0.4` | Linux | **Serveur 1** de la PME (premier installé : il génère la DEK) |
| enorah | `100.64.0.7` | Windows | **Serveur 2** de la PME (enrôlé auprès du serveur 1) |
| nael | `100.64.0.2` | Linux | **Témoin** etcd (sans données, sans application, ne consomme pas de poste) |
| celestine | `100.64.0.5` | Windows | Hors ligne : non utilisée |

Tenant utilisé : **AMANE Test** (licence de 3 postes : les deux serveurs en consomment deux). Aucune machine ne lui est rattachée à ce jour.

Avec deux serveurs et un témoin, etcd a trois membres : la perte d'une machine laisse une majorité, la **bascule automatique** est donc testable (§ 8). Le poste éditeur ne peut pas jouer de rôle dans le cluster : ses ports 2379, 5432 et 8008 sont pris par la pile du portail.

---

## 1. Avant la séance — poste éditeur (siradiou)

```powershell
tailscale ip -4                       # doit donner 100.64.0.6 ; sinon, prévenir pour réaligner RELAY_URL
cd C:\Users\Siradiou\saas-souverain
docker compose up -d                  # portail, PostgreSQL, etcd, registre
docker start ss-relay                 # s'il est arrêté
curl.exe http://100.64.0.6:8080/health    # doit contenir "authentification":true
curl.exe http://100.64.0.6:5000/v2/       # registre : {}
```

Dans `.env` : `RELAY_URL=http://100.64.0.6:8080` et `RELAY_SECRET` renseigné (ne jamais le copier ailleurs). Après tout changement du `.env` : `docker compose up -d --force-recreate backend`.

**Depuis jose, enorah et nael**, vérifier que l'éditeur est joignable (sinon : pare-feu Windows de siradiou, ports 8000, 5000, 8080 entrants sur l'interface Tailscale) :

```bash
curl -s http://100.64.0.6:8000/ -o /dev/null -w "%{http_code}\n"   # portail
curl -s http://100.64.0.6:5000/v2/                                  # registre
curl -s http://100.64.0.6:8080/health                               # relais
```

Sous Windows (enorah), même chose avec `curl.exe`.

---

## 2. Préparer listmonk — poste éditeur

### 2.1 Ce que l'on reprend du `docker-compose.yml` de listmonk

Le compose publié par listmonk (`https://github.com/knadh/listmonk/raw/master/docker-compose.yml`) lance **deux** services : `app` (listmonk) et `db` (PostgreSQL). Sous AMANE, on ne garde que **l'image de `app`** : la base est fournie par AMANE (PostgreSQL 17 en haute disponibilité, rôle et base `application` créés par la pile), et AMANE injecte ses identifiants au démarrage. Le service `db`, les ports et le volume du compose ne servent pas.

### 2.2 Ce qui a été vérifié sur listmonk (2026-11-05)

| Point | Constat |
|---|---|
| Image | `listmonk/listmonk:v6.2.0` (identique à `latest`), Alpine, `linux/amd64`. **Déjà téléchargée sur siradiou** |
| Interface | HTTP sur le port **9000** |
| Santé | `/health` répond **200** (vérifié avec une base jetable) |
| Base | PostgreSQL, configurée par variables d'environnement `LISTMONK_DB__…` ; les noms en **MAJUSCULES** sont acceptés (vérifié) |
| Tables | Créées par listmonk lui-même au premier démarrage (`--install --idempotent`), mises à jour par `--upgrade` |
| Compte administrateur | Créé dans l'interface à la **première visite** (aucun mot de passe dans le manifeste) |
| Accès Internet | Aucun nécessaire pour l'interface |
| Point d'entrée | `docker-entrypoint.sh` (gestion d'utilisateur et de secrets en fichiers) : on le garde en tête de la commande pour exécuter l'image comme son éditeur l'a prévu |

Limites connues sous AMANE, à ne pas compter comme des échecs :

- **Aucun courriel ne partira** : le réseau de l'application n'a pas de sortie (ni SMTP ni API d'envoi). On teste l'interface, les listes, les abonnés, le partage entre serveurs, la sauvegarde.
- **Fichiers téléversés** (médias) : stockés dans le conteneur, donc ni partagés entre serveurs ni conservés à la recréation. Ne pas les tester.
- listmonk tourne sur **les deux serveurs à la fois**, sur la même base. Sans envoi possible, sans conséquence ici.

### 2.3 Pousser l'image dans le registre de l'éditeur

AMANE n'exécute que des images de son registre, épinglées par digest. Sur siradiou (PowerShell) :

```powershell
docker tag listmonk/listmonk:v6.2.0 localhost:5000/editeurs/listmonk:6.2.0
docker push localhost:5000/editeurs/listmonk:6.2.0
```

**Le digest à retenir est celui de la dernière ligne du `docker push`** : `6.2.0: digest: sha256:… size: …`. C'est `<DIGEST>` ci-dessous (les 64 caractères après `sha256:`).

Ne pas prendre celui de `docker inspect` : il affiche l'empreinte de l'image chez Docker Hub, qui regroupe toutes les architectures, alors que le push n'envoie que la version `linux/amd64` présente sur le poste (message « only the available single-platform image was pushed »). Ce digest-là est inconnu du registre de l'éditeur, et la validation au catalogue le refuserait.

Poussé le 2026-11-05 : **`sha256:3089042a786beddb096410da3818b98ce9fe35bdc0a4ad4550f92be674b17291`** (présent dans le registre, `linux/amd64`, 7 couches).

### 2.4 Le manifeste à écrire

À saisir dans la console (§ 2.5), en remplaçant `<DIGEST>`. L'image s'écrit **sans l'hôte du registre** : le portail le préfixe par l'adresse que verra la PME.

```json
{
  "type_artefact": "docker",
  "image": "editeurs/listmonk@sha256:<DIGEST>",
  "commande": [
    "docker-entrypoint.sh",
    "sh",
    "-c",
    "./listmonk --install --idempotent --yes --config '' && ./listmonk --upgrade --yes --config '' && ./listmonk --config ''"
  ],
  "port": 9000,
  "sante": "/health",
  "variables": {
    "LISTMONK_APP__ADDRESS": "0.0.0.0:9000",
    "LISTMONK_DB__SSL_MODE": "disable",
    "TZ": "Etc/UTC"
  },
  "base_de_donnees": {
    "variables": {
      "LISTMONK_DB__HOST": "{hote}",
      "LISTMONK_DB__PORT": "{port}",
      "LISTMONK_DB__USER": "{utilisateur}",
      "LISTMONK_DB__PASSWORD": "{mot_de_passe}",
      "LISTMONK_DB__DATABASE": "{base}"
    }
  },
  "volumes": []
}
```

Ce que dit chaque champ :

| Champ | Rôle |
|---|---|
| `image` | L'image poussée au § 2.3, figée par son digest : la PME exécute exactement ce qui a été validé |
| `commande` | La commande du service `app` du compose de listmonk (installation idempotente, mise à jour, démarrage), précédée du point d'entrée de l'image. `--config ''` : listmonk ne lit que les variables d'environnement |
| `port`, `sante` | Port de l'interface, relayé par le nœud sur le port 9001 ; chemin sondé par le nœud |
| `variables` | Valeurs fixes : écoute sur toutes les interfaces du conteneur, pas de TLS vers PostgreSQL (réseau interne), fuseau horaire |
| `base_de_donnees.variables` | Variables que le **lanceur d'AMANE** remplit au démarrage avec les identifiants de la base `application` (joints par HAProxy) : `{hote}`, `{port}`, `{utilisateur}`, `{mot_de_passe}`, `{base}`. Aucun mot de passe n'est écrit dans le manifeste, et le portail ne le connaît pas |
| `volumes` | Aucun (voir les limites du § 2.2) |

Ce manifeste a été passé au validateur du portail le 2026-11-05 (avec un digest fictif) : il est accepté. Erreurs possibles à la saisie : guillemets typographiques au lieu de `"`, virgule en trop avant `}`, digest incomplet.

### 2.5 Ajouter au catalogue et valider

1. Console éditeur : `http://localhost:5173/applications` (compte éditeur).
2. **Nouvelle application** : nom `listmonk`, éditeur `knadh (listmonk)`, version `6.2.0`, coller le manifeste du § 2.4.
3. **Valider** : le portail vérifie que l'image existe dans le registre. Le statut passe à « validée » et le manifeste est figé. En cas de refus, le message dit quel champ corriger.

### 2.6 Rattacher à la licence d'AMANE Test

Console éditeur : `http://localhost:5173/licenses`, licence active d'AMANE Test, champ **Application** : remplacer « Compteur (exemple) » par **listmonk 6.2.0**, puis enregistrer.

### 2.7 « Recompiler » les installeurs : rien à recompiler

Les installeurs et la pile sont **générés par le portail à chaque téléchargement**. L'installeur télécharge lui-même la pile (`docker-compose.yml`) au moment où il s'exécute, avec l'application rattachée à la licence à cet instant. Il suffit donc de télécharger les installeurs **après** le § 2.6.

Contrôle depuis le poste éditeur. `<JETON_ENREGISTREMENT>` est à **remplacer** par le jeton d'enregistrement d'AMANE Test (un UUID, `xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx`), affiché dans la console éditeur : **Tenants**, AMANE Test, champ « jeton d'enregistrement ». Laissé tel quel, le portail répond `{"detail":"Format UUID invalide."}`.

Dans une invite `cmd` :

```bat
curl.exe -s "http://100.64.0.6:8000/api/tenants/pme/compose/?token=<JETON_ENREGISTREMENT>&type=serveur" -o pile.yml
findstr /R "image: RELAY_URL RELAY_AUTH_TOKEN LISTMONK" pile.yml
del pile.yml
```

Dans PowerShell, remplacer la ligne `findstr` par `Select-String -Path pile.yml -Pattern "image:|RELAY_URL|RELAY_AUTH_TOKEN|LISTMONK"` et `del` par `Remove-Item pile.yml`.

Attendu : un service `amane-application` en `100.64.0.6:5000/editeurs/listmonk@sha256:<DIGEST>`, les variables `LISTMONK_…`, toutes les images en `100.64.0.6:5000/…@sha256:`, `RELAY_URL` en `100.64.0.6:8080`, et un `RELAY_AUTH_TOKEN` de 64 caractères. Le fichier est supprimé à la fin : il contient le jeton du relais d'AMANE Test.

---

## 3. Télécharger les installeurs

Depuis chaque machine de la PME, dans un navigateur : `http://100.64.0.6:5173/mon-espace`, compte de la PME **AMANE Test**.

| Machine | Installeur | Fichier |
|---|---|---|
| jose (Linux) | **serveur**, Linux | `install-amane-test.sh` |
| enorah (Windows) | **serveur**, Windows | `install-amane-test.bat` |
| nael (Linux) | **témoin**, Linux (proposé par l'espace PME une fois les deux serveurs installés) | `install-amane-test-temoin.sh` |

Les installeurs détectent seuls l'adresse de la machine (adresse source de la route vers le portail, donc l'adresse Tailscale). Ils installent Docker si besoin, déclarent le registre `100.64.0.6:5000`, ouvrent les ports, vérifient le chiffrement du disque, téléchargent la pile et la démarrent.

---

## 4. Serveur 1 — jose (`100.64.0.4`, Linux)

```bash
sudo bash install-amane-test.sh
```

L'installeur doit annoncer « Premier serveur du cluster. » et finir en affichant le mot de passe pgAdmin : le noter.

Vérifications (quelques minutes après la fin) :

```bash
sudo docker ps --format "table {{.Names}}\t{{.Status}}"
#   amane-etcd, amane-orchestrateur, amane-postgresql, amane-haproxy, ss-node, amane-application, pgadmin
sudo docker exec amane-postgresql patronictl list          # 1 membre, Leader, nommé « jose »
sudo docker logs amane-application 2>&1 | tail -5          # « setup complete » puis « http server started on [::]:9000 »
sudo docker logs ss-node 2>&1 | grep -A1 "Identifiant"     # identifiant et mot de passe admin de la console du nœud
sudo docker logs ss-node 2>&1 | grep "Application"         # « Application : disponible »
```

- **listmonk** : `http://100.64.0.4:9001/` dans un navigateur. À la première visite, listmonk demande de **créer le compte administrateur** (nom d'utilisateur, courriel, mot de passe) : le créer et le noter. C'est le compte de l'application, distinct de celui de la console AMANE.
- Console du nœud AMANE : `https://100.64.0.4:9002/amane` (alerte du navigateur tant que le certificat n'est pas importé : `http://100.64.0.4:9002/amane/certificat`). Se connecter en `admin` avec le mot de passe affiché dans les journaux de `ss-node`. La console redirige vers **la page de récupération** : choisir **« Plus tard »** pour l'instant (§ 7.3).

**Attendre que listmonk réponde sur jose avant d'installer enorah** : c'est le premier démarrage qui crée les tables.

---

## 5. Serveur 2 — enorah (`100.64.0.7`, Windows), puis témoin — nael

### 5.1 Installer enorah

1. Clic droit sur `install-amane-test.bat`, **Exécuter en tant qu'administrateur**. Il doit annoncer « 1 serveur(s) déjà installé(s) : cette machine rejoindra le cluster ».
2. Vérifier qu'elle a rejoint le cluster (PowerShell) :

   ```powershell
   docker exec amane-postgresql patronictl list      # 2 membres : jose Leader, enorah Replica ou Sync Standby, en streaming
   docker exec amane-etcd etcdctl member list        # 2 membres started
   ```

### 5.2 Enrôler enorah

enorah n'a pas encore la DEK du cluster (elle ne peut ni sauvegarder ni ouvrir le journal).

- Sur la console de jose : `https://100.64.0.4:9002/amane/admin/enrolement` : **générer un code** (usage unique, durée limitée), et copier la commande affichée.
- Sur enorah :

  ```powershell
  docker exec ss-node ss-node enroler --depuis https://100.64.0.4:9002 --empreinte <EMPREINTE> --code <CODE>
  docker restart ss-node
  docker logs ss-node 2>&1 | Select-String "Journal|Application"
  ```

Attendu : « DEK du cluster reçue et enregistrée. », puis, après redémarrage, un journal ouvert (plus de « en attente d'enrôlement »).

### 5.3 Installer le témoin sur nael (`100.64.0.2`, Linux)

L'espace PME affiche maintenant « Installez un témoin sur une troisième machine ». Sur nael :

```bash
sudo bash install-amane-test-temoin.sh
sudo docker ps --format "table {{.Names}}\t{{.Status}}"   # amane-etcd et amane-temoin seulement : ni base, ni application
```

Puis, sur jose : `sudo docker exec amane-etcd etcdctl member list` : **3 membres** `started`. L'alerte « témoin » disparaît de l'espace PME.

### 5.4 Vue de l'éditeur

Console éditeur (`http://localhost:5173/devices`) : 2 serveurs et 1 témoin actifs pour AMANE Test, avec l'état du disque de chacun. La licence compte 2 postes sur 3 (le témoin n'en consomme pas).

---

## 6. Accès à listmonk orchestré par AMANE

### 6.1 L'interface par les deux serveurs

Depuis n'importe quelle machine du réseau Tailscale (y compris siradiou), dans un navigateur :

- `http://100.64.0.4:9001/` (jose) et `http://100.64.0.7:9001/` (enorah) : **même listmonk**, même compte administrateur.
- `https://<serveur>:9002/amane` : console AMANE du nœud, séparée de l'application.
- nael (témoin) ne sert pas l'application : `http://100.64.0.2:9001/` ne répond pas, c'est normal.

### 6.2 Les données sont partagées

1. Sur jose : créer une **liste** (ex. « Clients ») et un **abonné** dans cette liste.
2. Sur enorah : recharger la page des abonnés. **L'abonné doit apparaître.** Les deux serveurs écrivent sur le même primaire PostgreSQL (par HAProxy), répliqué en synchrone sur l'autre.
3. pgAdmin (`http://100.64.0.4:5050`, identifiants affichés par l'installeur) : la base `application` contient les tables de listmonk (`subscribers`, `lists`, `campaigns`…).

### 6.3 Le confinement tient

listmonk ne doit pouvoir joindre ni Internet ni l'éditeur. Sur jose :

```bash
RESEAU=$(sudo docker network ls --format '{{.Name}}' | grep amane-application)
sudo docker run --rm --network "$RESEAU" alpine wget -qT5 -O- http://example.com && echo "FUITE" || echo "confiné : OK"
sudo docker run --rm --network "$RESEAU" alpine wget -qT5 -O- http://100.64.0.6:8000/ && echo "FUITE" || echo "confiné : OK"
sudo docker inspect amane-application --format '{{range .Mounts}}{{.Destination}} {{end}}'   # pas de /amane/secrets
```

Dans listmonk, une campagne de test peut être créée, mais son envoi échouera (aucune sortie réseau) : c'est la preuve attendue du confinement, pas un défaut.

---

## 7. Sauvegarde et récupération

### 7.1 Sauvegarde chiffrée sur le relais

Sur **le primaire** (le `Leader` de `patronictl list`, a priori jose) :

```bash
sudo docker exec ss-node ss-node sauvegarder
#   Sauvegarde amane : sauvegarde-amane-<jour> (… octets chiffrés) déposée sur le relais
#   Sauvegarde application : sauvegarde-application-<jour> (…) déposée sur le relais
```

- Console éditeur, page **Relais** (`http://localhost:5173/relay`) : les nœuds d'AMANE Test apparaissent.
- Une lecture sans jeton est refusée (depuis n'importe quelle machine ; l'identifiant du tenant est dans la console éditeur) :

  ```bash
  curl -s -o /dev/null -w "%{http_code}\n" http://100.64.0.6:8080/api/blobs/<TENANT_ID>/sauvegarde-application-<jour>   # 401
  ```

`<jour>` : 1 = lundi … 7 = dimanche (jeudi 5 novembre : 4).

### 7.2 Restauration de la base de listmonk

1. Dans listmonk, supprimer l'abonné créé au § 6.2.
2. Sur le primaire : `sudo docker exec ss-node ss-node restaurer --base application --jour <jour>`. Attendu : « Base application restaurée depuis la sauvegarde du <date> (jour <jour>) ».
3. Recharger listmonk : l'abonné est revenu.

### 7.3 Récupération de la DEK (facultatif dans cette séance)

Console de jose : `https://100.64.0.4:9002/amane/admin/recuperation` : passphrase du gérant (12 caractères au moins, saisie deux fois), puis **imprimer les trois feuilles** (une part chacune). Le test de perte totale (`ss-node recuperer`) est décrit dans l'annexe du journal (point 17) ; il demande de réinstaller les deux serveurs à neuf et se fera dans une séance dédiée.

---

## 8. Bascule automatique

1. Repérer le primaire : `patronictl list` (sur n'importe quel serveur), ligne `Leader`.
2. **Couper brutalement** le primaire (alimentation, ou arrêt forcé de la machine virtuelle). Lancer un chronomètre.
3. Sur l'autre serveur, répéter `docker exec amane-postgresql patronictl list` : il doit passer `Leader` en quelques secondes. **Noter la durée.**
4. listmonk répond toujours par le serveur restant (`http://<serveur restant>:9001/`), et la liste et l'abonné sont intacts. Créer un second abonné : l'écriture doit réussir.
5. Rallumer la machine coupée : elle revient en `Replica`, puis `Sync Standby`, et le second abonné y est visible.

---

## 9. Grille de résultats

| # | Vérification | Résultat | Remarque |
|---|---|---|---|
| 1 | Éditeur joignable depuis jose, enorah et nael (portail, registre, relais) | ☐ | |
| 2 | Image listmonk poussée, digest noté | ☐ | |
| 3 | Manifeste accepté, application validée au catalogue | ☐ | |
| 4 | listmonk rattaché à la licence ; pile servie avec `amane-application`, les variables `LISTMONK_` et le jeton du relais | ☐ | |
| 5 | jose installé : 7 conteneurs, Leader, « Application : disponible » | ☐ | |
| 6 | listmonk sur `http://100.64.0.4:9001/`, compte administrateur créé | ☐ | |
| 7 | enorah installée, dans le cluster (Patroni et etcd) | ☐ | |
| 8 | enorah enrôlée (DEK reçue, journal ouvert) | ☐ | |
| 9 | Témoin nael installé : etcd à 3 membres, alerte disparue | ☐ | |
| 10 | listmonk sur `http://100.64.0.7:9001/` | ☐ | |
| 11 | Abonné créé sur un serveur, visible sur l'autre | ☐ | |
| 12 | listmonk confiné (ni Internet, ni éditeur, ni secrets) | ☐ | |
| 13 | Sauvegarde déposée ; lecture sans jeton refusée | ☐ | |
| 14 | Restauration de la base `application` | ☐ | |
| 15 | Console éditeur : 2 serveurs, 1 témoin, état du disque, 2 postes sur 3 | ☐ | |
| 16 | Bascule automatique, durée : ____ s ; listmonk toujours accessible | ☐ | |
| 17 | Retour de la machine coupée en `Sync Standby` | ☐ | |

---

## 10. En cas de problème

| Symptôme | Où regarder |
|---|---|
| L'installeur ne télécharge pas la pile (503) | Images non publiées : `media/node-images/pile.json` sur le poste éditeur |
| `pull` refusé : « http: server gave HTTP response to HTTPS client » | Registre non déclaré en `insecure-registries` (Docker Desktop : Settings, Docker Engine ; Linux : `/etc/docker/daemon.json`) |
| enorah ou nael ne rejoint pas le cluster | `docker logs amane-init` et `amane-orchestrateur` ; pare-feu (2379, 2380, 5432, 8008) ; adresse annoncée dans le `.env` du dossier d'installation (`NODE_IP` doit être en `100.64.0.x`) |
| « Application : INDISPONIBLE » | `docker logs amane-application` : `lancer : …` (identifiants de la base, manifeste), `error connecting to DB` (HAProxy, primaire), ou erreur d'installation de listmonk |
| listmonk demande de nouveau la création du compte sur enorah | enorah a été installée avant que jose ait terminé le premier démarrage : vérifier dans pgAdmin qu'il n'y a qu'un jeu de tables |
| Liens des courriels ou de l'abonnement en `localhost:9000` | Réglage de listmonk : Paramètres, Général, « URL racine » : mettre `http://100.64.0.4:9001` (sans effet sur le test) |
| Sauvegarde : 401 | Pile installée avant l'étape 10 : retélécharger la pile (§ 2.7) puis `docker compose up -d` dans le dossier d'installation |
| Sauvegarde : « DEK absente » | Machine non enrôlée (§ 5.2) |

Dossiers d'installation : `/opt/amane-pme` (Linux), `C:\ProgramData\Amane\PME` (Windows).

Consigner les résultats et les durées dans le journal `docs/refonte-v3/AMANE-Refonte-V3.md` (§ 6, nouvelle séance), puis régénérer le PDF.
