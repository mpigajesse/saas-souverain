# Bilan et fusion des deux branches : ce que tu dois faire

État au 2026-12-04. **Rien n'est fusionné.** C'est ton premier travail, avant toute mesure longue.

| Branche | Dernier commit | Contient en plus de l'autre |
|---|---|---|
| `campagne/viabilite` | `e7ae419` + ce document | Amorçage à premier serveur unique (équipe), superviseur corrigé, pilote et procédures de campagne |
| `correctifs-securite` | `d8c9ff6` | Maillage WireGuard, pile sans root, HTTPS du nœud, restauration corrigée (REST-01) |

Base commune : `3f22b1d` (2026-12-02). La limite de tentatives, le registre protégé par PME et le portail en HTTPS sont déjà dans les deux.

## 1. Bilan

| Sujet | État |
|---|---|
| Réplique en retard promue (perte de données) | corrigé, 0 écriture perdue sur 1 209 en laboratoire (306 sur 408 avant) |
| Primaire sain basculé pour une lenteur de 1,5 s | corrigé, 0 bascule en 5 passages |
| Perte du primaire | 5,2 s de médiane : **seuil de 5 s non tenu** |
| Isolement du primaire | 7,2 s au pire pour 8 s : marge mince |
| Veille, témoin redémarré, extinctions, calme long | **jamais mesurés** avec le code corrigé |
| Machines réelles, VM, VPS | rien de mesuré avec ce code |

Détails et preuves : [`RESULTATS.md`](RESULTATS.md).

**Pourquoi fusionner d'abord.** Sans `correctifs-securite`, V7 (un voisin de réseau voit les clés des secrets) et V4 (droits perdus après
une restauration) échouent à coup sûr. Le maillage change aussi le réseau du cluster : des bascules mesurées sans lui seraient à refaire.

## 2. Ce que la fusion donne

Essayé le 2026-12-04 sur une **copie jetable** des fichiers, avec les résolutions du § 3 :

| Contrôle | Résultat |
|---|---|
| `go build`, `go vet` | passent |
| Tests Go avec un vrai etcd, contrats, `tools/ha` | passent |
| Tests du tunnel (`maillage`) | passent sous Linux ; **deux échouent sous Windows**, sur `correctifs-securite` seule aussi |
| Django sur SQLite : migrations et 260 tests | passent, avec la migration de jonction |
| Rust, console web, images Docker, pile installée | **pas essayés** |

### Conflits signalés par Git : 5 fichiers

| Fichier | Que faire |
|---|---|
| `devices/models.py` | garder les deux classes |
| `devices/admin.py` | garder les deux classes ; chacune a besoin des deux méthodes qui suivent le conflit |
| `orchestrator-go/cmd/orchestrator/pme.go` | garder les deux côtés, **dans l'ordre du § 3** |
| `docs/refonte-v3/AMANE-Refonte-V3.md` | garder les deux côtés, renuméroter |
| `docs/refonte-v3/AMANE-Refonte-V3.pdf` | ne pas résoudre : le régénérer |

### Problèmes que Git ne signale pas

1. **Deux migrations `devices/0011`.** `migrate` refuse de démarrer. Créer une migration de jonction ; ne **pas** renommer les fichiers :
   des bases existantes ont déjà appliqué l'un ou l'autre.
2. **Deux ADR-012 différents.** L'amorçage garde le numéro (21 fichiers le citent), le maillage devient ADR-015 (3 fichiers).
3. **L'ordre des cas dans `pme.go`.** Avec le maillage, la vérification « cette machine a-t-elle changé d'adresse ? » se fait aussi au
   redémarrage. Si `DejaInitialise` passe avant, elle est sautée sans un mot, et tout compile quand même.

## 3. Fusionner

Prérequis : Git, Docker, Python 3.12 ou plus, Go 1.26.5 ou plus, Node.js. Sur ta machine Linux, pas sur le VPS.

```bash
git clone https://github.com/mpigajesse/saas-souverain.git && cd saas-souverain     # ou git fetch origin
git switch --no-track -c campagne/viabilite-securite origin/campagne/viabilite
git merge --no-commit origin/correctifs-securite
git diff --name-only --diff-filter=U        # attendu : les 5 fichiers ci-dessus. Un autre nom = une branche a bougé, relis avant
```

Pour tout annuler tant que rien n'est commité : `git merge --abort`.

**a) `devices/models.py`** : supprimer les trois marqueurs (`<<<<<<<`, `=======`, `>>>>>>>`), laisser deux lignes vides entre les classes.

**b) `devices/admin.py`** : importer `from .models import AnnonceMaillage, Device, ReservationAmorcage`, garder les deux classes, et finir **chacune** par :

```python
    def has_add_permission(self, request):
        return False

    def has_change_permission(self, request, obj=None):
        return False
```

**c) `orchestrator-go/cmd/orchestrator/pme.go`**, premier conflit : le maillage d'abord.

```go
	switch {
	case *dossierMaillage != "":
		if err := optionsEtcdMaillage(&o, *dossierMaillage); err != nil {
			logger.Error("maillage indisponible", "dossier", *dossierMaillage, "err", err)
			return 1
		}
		listePairs = o.Pairs
	case bootstrap.DejaInitialise(*donnees):
		// Redémarrage : la machine appartient déjà au cluster. Le portail
		// n'est pas consulté, son indisponibilité ne doit pas arrêter une PME.
	case *pairs != "":
```

Second conflit : écrire le rôle, **puis** remettre les droits des volumes. Attention à l'accolade qui ferme le premier `if`.

```go
	// Création forcée (-nouveau-cluster) : l'opérateur décide, NODE_MODE compris.
	if decision != nil && *secrets != "" && !*nouveau {
		if err := bootstrap.EcrireRole(*secrets, decision.PremierServeur); err != nil {
			logger.Error("écriture du rôle du nœud impossible", "err", err)
			return 1
		}
	}
	// En dernier : l'amorçage vient d'écrire dans le volume d'etcd.
	for _, p := range proprietaires {
		n, err := bootstrap.Approprier(p)
		if err != nil {
			logger.Error("droits du volume impossibles", "dossier", p.Dossier, "err", err)
			return 1
		}
		if n > 0 {
			logger.Info("volume remis à son compte", "dossier", p.Dossier, "uid", p.UID, "fichiers", n)
		}
	}
```

**d) Le journal** `docs/refonte-v3/AMANE-Refonte-V3.md` : d'abord renuméroter le maillage.

```bash
export LC_ALL=C.UTF-8
sed -i -E '/WireGuard|[Mm]aillage|[Tt]unnel|trafic entre machines|F2b/ s/ADR-012/ADR-015/g' docs/refonte-v3/AMANE-Refonte-V3.md
sed -i 's/ADR-012/ADR-015/g' BUGS_ET_CORRECTIFS_SECURITE.md CLAUDE.md
grep -c ADR-015 docs/refonte-v3/AMANE-Refonte-V3.md      # 7
grep -n ADR-012 docs/refonte-v3/AMANE-Refonte-V3.md      # 4 lignes, toutes sur l'amorçage
```

Puis, à la main, garder les deux côtés de chaque conflit :

- en-tête : `version: 2.19`, date du jour ;
- historique : garder les lignes 2.12 à 2.16 de `correctifs-securite` ; les deux lignes de la campagne deviennent 2.17 (amorçage) et
  2.18 (campagne) ; ajouter 2.19, la fusion ;
- décisions : ADR-012 (amorçage), ADR-013, ADR-014, puis ADR-015 (maillage), dans le tableau comme dans le texte ;
- points ouverts : garder les trois lignes.

**e) Le PDF, la migration, et le contrôle qu'il ne reste rien :**

```bash
git checkout --ours docs/refonte-v3/AMANE-Refonte-V3.pdf
sudo apt install -y fonts-dejavu-core
python3 -m venv .venv && . .venv/bin/activate && pip install -r requirements.txt reportlab
python docs/refonte-v3/generer_pdf.py

cat > /tmp/reglages_essai.py <<'P'
from config.settings import *
DATABASES = {'default': {'ENGINE': 'django.db.backends.sqlite3', 'NAME': '/tmp/essai.sqlite3'}}
P
export PYTHONPATH=/tmp:. DJANGO_SETTINGS_MODULE=reglages_essai SECRET_KEY=essai DB_NAME=x DB_USER=x DB_PASSWORD=x DEBUG=True
python manage.py makemigrations --merge --noinput devices      # crée devices/migrations/0013_merge_…
python manage.py makemigrations --check --dry-run              # « No changes detected »

git grep -nE '^(<<<<<<<|>>>>>>>) ' -- ':!*.pdf'                # ne doit rien afficher
```

## 4. Vérifier avant de commiter

```bash
python manage.py migrate && python manage.py test              # 260 tests ou plus

docker run -d --rm --name etcd-essai -p 12379:2379 quay.io/coreos/etcd:v3.5.5 \
  etcd --listen-client-urls http://0.0.0.0:2379 --advertise-client-urls http://localhost:12379
(cd orchestrator-go && go build ./... && go vet ./... && AMANE_TEST_ETCD=localhost:12379 go test ./... -count=1 -p 1)
(cd tests && go test ./... -count=1)
(cd tools/ha && HA_ETCD=localhost:12379 go test ./... -count=1)
docker stop etcd-essai
python -m unittest discover -s tools/campagne

(cd spike && cargo test)                                       # sans Rust : docker run --rm -v "$PWD":/src -w /src/spike rust:1.88-bookworm cargo test
(cd frontend && npm ci && npm run lint && npm run build)
```

`HA_ETCD` et `AMANE_TEST_ETCD` comptent : sans elles, les tests qui ont besoin d'etcd sont **ignorés et affichés comme réussis**.

Tout passe :

```bash
git add -A && git status --short | grep -vE '^[AMDR] '         # rien d'inattendu : ni .env, ni base, ni .venv
git commit -m "merge: correctifs-securite dans la campagne de viabilité"
git push -u origin campagne/viabilite-securite
```

Ouvre ensuite une pull request vers `integration-v3` : la CI se lance dessus. **Ne la fusionne pas** sans l'accord de l'équipe.
`fix/campagne-c04-r02` n'est pas à inclure : elle a deux défauts connus (limite de 1 Go du relais perdue, fichiers `.tmp` jamais nettoyés).

## 5. Trois doutes à lever juste après la fusion

Je les ai vus en lisant le code fusionné. **Aucun n'est prouvé** : commence par les essayer.

| # | Doute | Essai | Si c'est confirmé |
|---|---|---|---|
| 1 | Avec le maillage, le tunnel accepte la connexion même si le PostgreSQL local est mort. Le superviseur pourrait le croire « lent » et attendre jusqu'à 5 s de plus (`battementLocal`, `connexionAcceptee`) | copie l'inventaire ; pour les deux serveurs, remplace la commande `couper` par `ssh … docker kill amane-postgresql` et `allumer` par `ssh … docker start amane-postgresql` ; `lancer coupure_primaire --passages 10`, avec puis sans maillage | interroger directement le conteneur local au lieu de l'adresse du tunnel |
| 2 | Avec le maillage, l'amorçage ne demande plus rien au portail : la licence n'est pas contrôlée **avant** l'entrée dans etcd | V9 c), licence de deux postes et troisième serveur ; `etcdctl member list` doit rester à 3 | demander aussi la décision du portail dans le cas maillage |
| 3 | Le tunnel coupe les connexions d'une machine après 3 s de silence, et la marge de V3 est mince | V3 avec le maillage, 10 passages, avant la longue série | revoir le délai avec l'équipe, pas le seuil |

## 6. Ce qui change dans les autres documents, une fois fusionné

| Document | Changement |
|---|---|
| `INSTALLATION.md` § 1 | ajouter `MAILLAGE_WIREGUARD=True` au `.env` du VPS. Il ne vaut que pour les PME créées **ensuite** : publier les images d'abord, créer la PME « Banc » après |
| `INSTALLATION.md` § 1 | après `publier-pile.sh`, `grep niveau media/node-images/pile.json` doit donner `2`. Avec `1`, la pile tourne en root et sans maillage |
| `INSTALLATION.md` § 4 | la première machine affiche un **code de cluster** ; les deux autres, témoin compris, le demandent. C'est un secret de la PME : jamais dans le dépôt ni dans une conversation avec une IA |
| `INSTALLATION.md` § 4 | la console passe sur le port **9002**, en HTTPS dès que la PME a son autorité : `https://192.168.122.11:9002/amane/admin/enrolement` |
| V4 | avant de réinstaller, supprimer dans `/admin/` les annonces de maillage **et** la réservation d'amorçage de la PME |
| V7 | attendu : plus rien d'ouvert sauf 9001, 9002, 51820/udp et le SSH de la VM. Le refaire une fois sans maillage, comme témoin positif |
| V13 | etcd ne publie plus son port sur l'adresse de la machine : le témoin qui ne revenait pas seul est peut-être réglé. À prouver, car le tunnel, lui, la publie toujours |

## 7. Ton travail, dans l'ordre

| Étape | Faire | Terminé quand |
|---|---|---|
| 1 | Fusion (§ 3 et 4) | tous les tests passent, branche poussée, pull request ouverte |
| 2 | Laboratoire : `README.md`, étape 1. Les quatre scénarios jamais mesurés d'abord (commandes ci-dessous) | mêmes verdicts que `RESULTATS.md`, quatre lignes de plus |
| 3 | Banc : `INSTALLATION.md` avec les changements du § 6 | `controler` répond « cluster sain », installation corrigée dans le document |
| 4 | Les trois doutes (§ 5) | un verdict écrit pour chacun |
| 5 | Figer la version : `git tag v3-banc-2 && git push origin v3-banc-2` | plus aucune modification du code pendant la campagne |
| 6 | V1 à V14, dans l'ordre et avec les portes du `README.md` | tableau § 3 de `RESULTATS.md` rempli |
| 7 | Conclusion d'une page : GO, GO limité ou NO-GO | relue par l'équipe |

Étape 2, les scénarios manquants. Prévois 4 Go de mémoire **libre** : ici, la série a été arrêtée faute de mémoire.

```bash
docker build -t amane-orchestrator:lab orchestrator-go
LAB_DECOUVRIR=true bash ha-lab/chaos.sh temoin replique_en_retard
I=tools/campagne/inventaire.ha-lab.json
for s in veille_primaire redemarrage_temoin extinction_generale extinction_decalee; do
  python3 tools/campagne/campagne.py -i $I lancer $s --passages 5 --attente 25 --observation 90 --version $(git rev-parse --short HEAD)
done
```

Le laboratoire n'utilise pas le maillage : il vérifie le superviseur, pas le tunnel. Seul le banc de VM vérifie les deux ensemble.

## 8. Ce qu'aucune des deux branches ne corrige

Attends-toi à ces échecs. Note-les, n'essaie pas de les corriger pendant la campagne.

| Test | Défaut |
|---|---|
| V1 | 5,2 s pour un seuil de 5 s |
| V6 b) | une application malveillante peut faire sortir des données par le navigateur |
| V8 | la révocation d'une machine volée ne change la clé que sur un serveur ; avec le maillage, il faut réinstaller le cluster avec un nouveau code |
| V9 b) | portail bloqué : une licence expirée n'a aucun effet |
| V14 `C9a` | une application gelée n'est pas signalée |

## 9. Décisions à demander à l'équipe avant l'étape 5

1. Les six questions à la fin du [`README.md`](README.md). La sixième (version de base) est réglée par cette fusion.
2. Le maillage devient-il le mode **par défaut** des nouvelles PME ? Conseil : oui, si V7 et les trois doutes passent.
3. Sans maillage, une réplique débranchée bloque les écritures 19 à 20 s, contre 4 à 5 s avec. Faut-il régler `wal_sender_timeout` ?
   Conseil : seulement si le mode sans maillage reste proposé.
