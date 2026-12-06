# Monter le banc : une machine et un VPS

Trois machines virtuelles jouent la PME sur ta machine. Le VPS joue l'éditeur.

```
 TA MACHINE (Linux, KVM)                                  VPS (Ubuntu)
 ┌──────────────────────────────────────────┐            ┌───────────────────┐
 │ amane-m1  serveur   192.168.122.11       │            │ portail  443      │
 │ amane-m2  serveur   192.168.122.12       │  tunnel    │ registre 443 /v2/ │
 │ amane-m3  témoin    192.168.122.13       │    SSH     │ relais   8443     │
 │                                          │            │                   │
 │ hôte      192.168.122.1  :443 :8443 ═════╪════════════╪══> 127.0.0.1      │
 │           campagne.py (coupe les VM)     │            │                   │
 └──────────────────────────────────────────┘            └───────────────────┘
```

Les VM croient que l'éditeur est en `192.168.122.1`. Deux raisons :

- l'installeur annonce l'adresse de l'interface qui mène au portail : ce doit être celle du réseau des VM ;
- rien n'est ouvert sur Internet à part SSH.

**Pas de serveur de la PME sur le VPS.** Le témoin serait forcément avec l'un des deux serveurs. Si cette
machine tombait, il ne resterait qu'un vote sur trois et aucune bascule ne serait possible.

## 0. Ce qu'il faut

| | Minimum | Vérifier |
|---|---|---|
| Ta machine | 4 cœurs, 16 Go de mémoire, 80 Go de disque libre, KVM, droits root | `nproc; free -g; df -h; ls -l /dev/kvm` |
| VPS | 2 cœurs, 4 Go, 40 Go, Ubuntu 24.04, accès root par clé SSH | `nproc; free -g; df -h` |

Les VM prennent 4 Go chacune pour un serveur, 2 Go pour le témoin. Sans droits root sur ta machine, voir le § 7.

## 1. Le VPS : l'éditeur

**D'abord le pare-feu du fournisseur** (pas `ufw`, que Docker contourne) : n'autoriser en entrée que le port 22.
Depuis un autre réseau, `nc -zv <VPS> 443` doit échouer, pendant toute la campagne.

```bash
git clone https://github.com/mpigajesse/saas-souverain.git && cd saas-souverain
git checkout campagne/viabilite-securite     # ta branche de fusion, voir BILAN-ET-FUSION.md
sudo bash relay-deploy/setup.sh      # installe Docker, construit et lance le relais
```

Le script affiche `RELAY_SECRET` : il est aussi dans `relay-deploy/.env`. Il ne va que dans le `.env` du portail.

```bash
cp .env.example .env && chmod 600 .env && nano .env
```

| Variable | Valeur |
|---|---|
| `SECRET_KEY`, `DB_PASSWORD` | deux valeurs différentes de `openssl rand -hex 32` |
| `DEBUG` | `False` |
| `ALLOWED_HOSTS` | `192.168.122.1,localhost,127.0.0.1,backend` |
| `FRONTEND_ORIGINS` | `https://192.168.122.1` |
| `AMANE_HOTE_TLS` | `192.168.122.1` |
| `RELAY_URL` | `https://192.168.122.1:8443` |
| `RELAY_SECRET` | celui de `relay-deploy/.env` |
| `REGISTRE_TLS` | `True` |
| `REGISTRE_HTTP` | `127.0.0.1:5000` |

Puis créer la base du portail, une seule fois :

```bash
sudo docker compose up -d etcd postgres-primary postgres-replica
sudo docker exec postgres-primary patronictl list        # attendre une ligne « Leader … running »
MDP=$(grep '^DB_PASSWORD=' .env | cut -d= -f2-)
P=$(sudo docker exec postgres-primary patronictl list -f json | python3 -c "import json,sys;print(next(m['Member'] for m in json.load(sys.stdin) if m['Role']=='Leader'))")
echo "create role amane_admin login password '$MDP'; create database saas_editor owner amane_admin;" | sudo docker exec -i "$P" psql -U postgres
sudo docker compose up -d --build
sudo docker compose exec backend python manage.py createsuperuser
```

Si `$P` vaut `postgres-replica`, remettre le rôle au primaire attendu par le portail :
`sudo docker exec postgres-primary patronictl switchover --leader postgres-replica --candidate postgres-primary --force`.

Publier les images de la pile et l'application :

```bash
sudo docker build -f spike/node/Dockerfile -t ss-node:latest spike
sudo bash scripts/publier-pile.sh                        # écrit media/node-images/pile.json
sudo docker pull listmonk/listmonk:v6.2.0
sudo docker tag listmonk/listmonk:v6.2.0 localhost:5001/editeurs/listmonk:6.2.0
sudo docker push localhost:5001/editeurs/listmonk:6.2.0  # garder le digest de la dernière ligne
```

## 2. Le tunnel, depuis ta machine

À laisser ouvert pendant l'installation et les sauvegardes (`sudo`, car 443 est un port réservé ; `-i`, car root n'a pas ta clé) :

```bash
sudo ssh -i ~/.ssh/<ta clé> -N -o ServerAliveInterval=15 -o ExitOnForwardFailure=yes \
  -L 192.168.122.1:443:127.0.0.1:443 -L 192.168.122.1:8443:127.0.0.1:8443 <utilisateur>@<VPS>
```

L'adresse `192.168.122.1` existe dès que le réseau `default` de libvirt est démarré (§ 3).
Contrôle : `curl -sk https://192.168.122.1/api/auth/csrf/ -o /dev/null -w '%{http_code}\n'` donne `200`.

Couper ce tunnel simule une **panne d'Internet** de la PME. C'est utile pour V9 et V13.

## 3. Les trois VM

```bash
sudo apt install -y qemu-system-x86 libvirt-daemon-system virtinst cloud-image-utils
sudo usermod -aG libvirt $USER      # puis se reconnecter
export LIBVIRT_DEFAULT_URI=qemu:///system
virsh net-start default; virsh net-autostart default
ssh-keygen -t ed25519 -N "" -f ~/.ssh/amane-campagne
sudo wget -O /var/lib/libvirt/images/noble.img https://cloud-images.ubuntu.com/noble/current/noble-server-cloudimg-amd64.img
```

```bash
for n in 1 2 3; do
  nom=amane-m$n; mem=4096; [ $n = 3 ] && mem=2048
  virsh net-update default add ip-dhcp-host \
    "<host mac='52:54:00:77:00:1$n' name='$nom' ip='192.168.122.1$n'/>" --live --config
  cat > $nom.yaml <<EOF
#cloud-config
hostname: $nom
disable_root: false
users:
  - name: root
    ssh_authorized_keys: ["$(cat ~/.ssh/amane-campagne.pub)"]
EOF
  cloud-localds $nom-seed.img $nom.yaml
  sudo mv $nom-seed.img /var/lib/libvirt/images/
  sudo qemu-img create -f qcow2 -F qcow2 -b /var/lib/libvirt/images/noble.img /var/lib/libvirt/images/$nom.qcow2 25G
  virt-install --name $nom --memory $mem --vcpus 2 --os-variant ubuntu22.04 --import --noautoconsole \
    --disk /var/lib/libvirt/images/$nom.qcow2,cache=none \
    --disk /var/lib/libvirt/images/$nom-seed.img,readonly=on \
    --network network=default,mac=52:54:00:77:00:1$n
done
```

`cache=none` compte : sans lui, une coupure simulée laisse l'hôte finir d'écrire ce que la VM croyait perdu.

Contrôle : `ssh -i ~/.ssh/amane-campagne root@192.168.122.11 'ip -4 -br addr; timedatectl | grep synchronized'`,
et la même chose pour `.12` et `.13`.

## 4. La PME

Dans un navigateur de ta machine, `https://192.168.122.1` (accepter l'autorité interne) :

1. **Applications** : nouvelle application `listmonk`, avec le manifeste de `FICHE-TEST-V3.md` § 2.4 et le digest du § 1. **Valider**.
2. **Tenants** : créer la PME « Banc » ; **Licences** : 2 postes, application `listmonk`, échéance dans un an.
3. Se connecter avec le compte de la PME, télécharger l'installeur Linux **serveur** et celui du **témoin**.

```bash
C="-i $HOME/.ssh/amane-campagne"
scp $C installeur-serveur.sh root@192.168.122.11:/root/ && ssh -t $C root@192.168.122.11 bash /root/installeur-serveur.sh
```

Attendre que `docker ps` montre `ss-node` sain sur `amane-m1`, puis la même commande sur `amane-m2`.
Enrôler `amane-m2` : console `http://192.168.122.11:9001/amane/admin/enrolement`, puis la commande qu'elle affiche.
Finir par l'installeur **témoin** sur `amane-m3`.

Le premier mot de passe de la console est affiché une seule fois : `docker logs ss-node | grep -A5 "PREMIER DÉMARRAGE"`.

Configurer tout de suite **`/amane/admin/recuperation`** : la passphrase et les trois feuilles restent chez toi, jamais
dans le dépôt, une capture ou une conversation avec une IA. V4 en dépend.

## 5. Vérifier

```bash
cp tools/campagne/inventaire.vm.exemple.json tools/campagne/inventaire.json
python3 tools/campagne/campagne.py -i tools/campagne/inventaire.json controler
```

Attendu : `Inventaire correct, cluster sain, primaire : amane-m1`. Le script n'abîme rien avec `controler`.

L'inventaire ne contient que des commandes : il s'adapte à un autre hyperviseur. `couper` doit être **brutal**
(`virsh destroy`), jamais un arrêt propre. `isoler` doit couper **tout** le réseau de la VM.

## 6. Photographier le banc neuf

Avant toute panne, VM éteintes proprement (`virsh shutdown`), puis :

```bash
for n in 1 2 3; do virsh snapshot-create-as amane-m$n neuf; done     # retour : virsh snapshot-revert amane-mN neuf
```

Toujours revenir en arrière sur les **trois** VM ensemble. Revenir sur une seule fabrique une panne qui n'existe pas.

## 7. Sans droits root sur ta machine

`tools/bench/` crée trois VM QEMU sans root (`docs/tests/BANC-VM.md`). Ce banc a trois serveurs, sans témoin, avec un
faux portail : il convient au pilier « ne rien perdre », pas au reste. Écrire alors son propre inventaire, avec les
commandes du moniteur QEMU : `system_reset` ou `quit` pour couper, `set_link n0 off` et `set_link n1 off` pour isoler,
`stop` et `cont` pour figer.

## Ce qui n'a pas été essayé

Cette procédure est écrite à partir du code et des installeurs. Les commandes du VPS, du tunnel et de `virt-install`
n'ont **pas** été exécutées ensemble : le poste où elle a été rédigée n'a pas KVM. Corrige ce fichier au fur et à mesure,
c'est le premier livrable.

## Notes du banc 2026-12-04 (adaptations validées)

Ce que l'exécution réelle a imposé, à reporter ici :

1. **VPS partagé** : l'éditeur ne monopolise pas 443/8443 du VPS. Sur le VPS, la pile éditeur écoute en
   `127.0.0.1:` sur des ports dédiés — 10443 (portail https), 18443 (relais tls), 15000 (registre http),
   15001 (registre publication), 12000 (backend), 16000 (relais direct). Sans Prometheus/Grafana.
2. **Tunnel** : les PME joignent l'éditeur en `192.168.122.1:443/:8443`. Un `docker run --net=host alpine/socat`
   écoute ces deux ports et les renvoie vers un tunnel SSH (`ssh -F /dev/null -L 127.0.0.1:11043:127.0.0.1:10443`,
   **jamais `-o ClearAllForwardings`** : il efface aussi les `-L`). Vérifier : `curl -sk https://192.168.122.1/api/auth/csrf/` → 200.
3. **Caddy en conteneur, site sinon une IP** : caddy choisit le certificat selon l'IP de connexion (celle du
   conteneur), pas celle du site → `tlsv1 alert internal error` avec les clients modernes. Correctif : ajouter
   `default_sni 192.168.122.1` dans le bloc global du Caddyfile déployé.
4. **Root-less** : `virt-install --cloud-init user-data=…` (pas de `cloud-localds`), disques qcow2 sur `/mnt/data`,
   réseau libvirt `default` (virbr0 reste DOWN tant qu'aucune VM n'est attachée, l'IP 192.168.122.1 reste servie par l'hôte).
5. **Pulls Docker dans la VM** : limiter la parallélisation (`/etc/docker/daemon.json` :
   `{"max-concurrent-downloads": 2, "max-download-attempts": 6}`), sinon 64 connexions TLS simultanées étouffent le tunnel SSH.
6. **Relais** : intégré au compose éditeur (caddy `reverse_proxy ss-relay:8080`), pas de `host.docker.internal`
   (le relais n'est publié que sur 127.0.0.1).
7. `MAILLAGE_WIREGUARD=True` au `MAILLAGE` : le code de cluster est créé par le premier serveur et saisi sur les
   autres (`AMANE_CODE_CLUSTER` ou invite) ; le jeton d'enregistrement du tenant est embarqué dans l'installeur.
8. **Secrets et permissions** : ne jamais stocker un secret sur un montage dont les permissions Unix sont ignorées
   (`fuseblk` : tout apparaît en 777, `chmod 600` sans effet). Sur ce banc, `/mnt/data` est dans ce cas : les
   secrets (identifiants, jeton d'API, code de cluster) sont dans `/home/jose/.amane-campagne/` (ext4, `700`/`600`).
9. **Console listmonk et jeton d'API (V14)** : l'installation ne crée pas d'administrateur ; le créer via l'UI.
   Le jeton d'un utilisateur `type=api` est stocké **haché SHA-256** dans `users.password` et mis en cache en
   mémoire. S'il est inséré à la main, insérer le haché puis **redémarrer l'application** (le cache ne se recharge
   pas tout seul). Jeton de campagne : fichier `600` hors dépôt, jamais affiché.
