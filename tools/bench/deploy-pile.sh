#!/usr/bin/env bash
# -----------------------------------------------------------------------------
# A-00 — Déploiement de la pile PME AMANE sur le banc de trois VM réelles.
#
# Prérequis : banc démarré (tools/bench/create-bench.sh).
#
# 1. Docker dans chaque VM (get.docker.com via le NAT de ens3) puis
#    `docker run --rm hello-world` ;
# 2. images construites depuis LE CODE DU DÉPÔT (nœud, orchestrateur) ou
#    tirées de leur registre public (versions de scripts/publier-pile.sh),
#    étiquetées `amane-banc/<nom>:<commit>` puis chargées dans chaque VM sans
#    registre : `docker save | gzip | ssh … 'gunzip | docker load'` ;
# 3. portail factice sur m1 (le banc est isolé du vrai portail) ;
# 4. pile déployée depuis templates/tenants/docker-compose.yml.tmpl
#    (rendu par render-compose.py).
#
# Usage : deploy-pile.sh                une machine après l'autre (m1 fonde)
#         deploy-pile.sh --simultane    les trois en même temps (ADR-012) ;
#                                       exige un banc neuf (destroy-bench.sh
#                                       puis create-bench.sh)
#
# Variables : AMANE_REGISTRATION_TOKEN (sinon lu dans /opt/amane-pme/.env, sinon
# valeur factice : le portail du banc ne le contrôle pas) ; IMAGE_APPLICATION
# (défaut listmonk/listmonk:v6.2.0).
#
# Idempotent : chaque étape est sautée si déjà faite (Docker présent, image
# déjà chargée avec le même ID, conteneurs déjà en place).
# -----------------------------------------------------------------------------
set -euo pipefail

BASE=/mnt/data/amane-bench
LOGS=$BASE/logs
PILE=$BASE/pile
REPO=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
CLE_USAGE=/tmp/opencode/amane-bench-cle
VM_LIST=(m1 m2 m3)

declare -A IP_LAN=([m1]=10.77.0.11 [m2]=10.77.0.12 [m3]=10.77.0.13)
declare -A PORT_SSH=([m1]=2211 [m2]=2212 [m3]=2213)
# Le rôle vient du portail (ADR-012) : `passive` partout prouve que sa
# désignation l'emporte sur le .env.
NODE_MODE=passive
SIMULTANE=non
case "${1:-}" in
    --simultane) SIMULTANE=oui ;;
    "") ;;
    *) echo "Usage : $0 [--simultane]" >&2; exit 2 ;;
esac

SSH_OPTS=(-o BatchMode=yes -o StrictHostKeyChecking=accept-new
          -o UserKnownHostsFile=$BASE/known_hosts -o ConnectTimeout=5 -o LogLevel=ERROR
          -i $CLE_USAGE)

log()  { printf '[deploy-pile] %s\n' "$*"; }
fail() { printf '[deploy-pile] ERREUR : %s\n' "$*" >&2; exit 1; }

vmssh() { local m=$1; shift; ssh -p "${PORT_SSH[$m]}" "${SSH_OPTS[@]}" etudiant@127.0.0.1 "$@"; }
vmscp() { local m=$1; shift; scp -P "${PORT_SSH[$m]}" "${SSH_OPTS[@]}" "$@" "etudiant@127.0.0.1:"; }

attendre() { # attendre <desc> <timeout_s> <machine> <commande distante>
    local desc=$1 limite=$2 m=$3 cmd=$4 debut=$SECONDS
    log "attente : $desc"
    until vmssh "$m" "$cmd" 2>/dev/null; do
        [ $((SECONDS - debut)) -ge "$limite" ] && fail "délai dépassé : $desc"
        sleep 5
    done
    log "OK : $desc ($((SECONDS - debut)) s)"
}

# Jeton du tenant (jamais affiché).
TOKEN=${AMANE_REGISTRATION_TOKEN:-}
if [ -z "$TOKEN" ] && [ -r /opt/amane-pme/.env ]; then
    TOKEN=$(grep -E '^REGISTRATION_TOKEN=' /opt/amane-pme/.env | head -1 | cut -d= -f2- || true)
fi
TOKEN=${TOKEN:-00000000-0000-0000-0000-000000000000}

# --------------------------------------------------------------- images ------
# La version est le commit ; `-modifie` signale un dépôt avec des changements
# non commités : deux personnes ne comparent leurs résultats qu'à version égale.
VERSION=$(git -C "$REPO" describe --always --abbrev=12 --exclude '*' --dirty=-modifie)
NOMS=(noeud orchestrateur postgresql etcd haproxy application)
log "version testée : $VERSION"

docker build -q -t "amane-banc/noeud:$VERSION" -f "$REPO/spike/node/Dockerfile" "$REPO/spike" >/dev/null \
    || fail "construction du nœud"
docker build -q -t "amane-banc/orchestrateur:$VERSION" "$REPO/orchestrator-go" >/dev/null \
    || fail "construction de l'orchestrateur"
for nom in postgresql etcd haproxy; do
    source=$(grep -E "^$nom\|" "$REPO/scripts/publier-pile.sh" | cut -d'|' -f2)
    [ -n "$source" ] || fail "image $nom introuvable dans scripts/publier-pile.sh"
    docker pull -q "$source" >/dev/null || fail "tirage de $source"
    docker tag "$source" "amane-banc/$nom:$VERSION"
done
IMAGE_APPLICATION=${IMAGE_APPLICATION:-listmonk/listmonk:v6.2.0}
docker image inspect "$IMAGE_APPLICATION" >/dev/null 2>&1 || docker pull -q "$IMAGE_APPLICATION" >/dev/null \
    || fail "tirage de $IMAGE_APPLICATION"
docker tag "$IMAGE_APPLICATION" "amane-banc/application:$VERSION"

# ---------------------------------------------------------------- 0. rendu ---
mkdir -p "$PILE" "$LOGS"
python3 "$REPO/tools/bench/render-compose.py" --sans-pgadmin --images-locales "$VERSION" > "$PILE/compose.yml"
for m in "${VM_LIST[@]}"; do
    cat > "$PILE/.env-$m" <<EOF
NODE_IP=${IP_LAN[$m]}
NODE_HOSTNAME=$m
NODE_MODE=$NODE_MODE
WEB_PORT=9001
SAAS_URL=http://${IP_LAN[m1]}:5173
RELAY_URL=http://10.77.0.254:8080
REGISTRATION_TOKEN=$TOKEN
TENANT_ID=ea49c4c4-f46f-464d-b5db-4fb5928b7e49
PGADMIN_EMAIL=admin@pmeamane-test.com
CHIFFREMENT_DISQUE=non
EOF
done
docker compose -f "$PILE/compose.yml" --env-file "$PILE/.env-m1" config --quiet \
    || fail "compose du banc invalide"
log "compose du banc rendu depuis le gabarit et validé (sans pgadmin)"

# ------------------------------------------------- 1-2. Docker + images -----
# Marqueur d'exécution : les journaux de préparation sont cumulatifs.
RUN_MARK="=== exécution $(date -Is) ==="

prep_vm() {
    local m=$1
    {
        if ! vmssh "$m" "docker info >/dev/null 2>&1"; then
            log "[$m] installation de Docker (get.docker.com)…"
            vmssh "$m" "curl -fsSL https://get.docker.com | sudo sh" \
                || { echo "FIN-VM-KO $m"; return 1; }
            vmssh "$m" "sudo usermod -aG docker etudiant"
            log "[$m] Docker installé"
        else
            log "[$m] Docker déjà présent"
        fi
        if ! vmssh "$m" "docker image inspect hello-world >/dev/null 2>&1"; then
            vmssh "$m" "docker pull hello-world" \
                || docker save hello-world | gzip | vmssh "$m" "gunzip | docker load" \
                || { echo "FIN-VM-KO $m"; return 1; }
        fi
        vmssh "$m" "docker run --rm hello-world 2>&1 | grep -q 'Hello from Docker!'" \
            || { echo "FIN-VM-KO $m"; return 1; }
        log "[$m] docker run --rm hello-world : OK"

        # Empreinte du contenu : identique quel que soit le magasin d'images de
        # chaque Docker, contrairement à l'ID.
        local nom ref empreinte
        local format='{{.Created}} {{json .RootFS.Layers}}'
        for nom in "${NOMS[@]}"; do
            ref="amane-banc/$nom:$VERSION"
            empreinte=$(docker image inspect "$ref" --format "$format")
            if [ "$(vmssh "$m" "docker image inspect $ref --format '$format'" 2>/dev/null)" != "$empreinte" ]; then
                log "[$m] chargement de $ref…"
                docker save "$ref" | gzip | vmssh "$m" "gunzip | docker load" >/dev/null \
                    || { echo "FIN-VM-KO $m"; return 1; }
            fi
            [ "$(vmssh "$m" "docker image inspect $ref --format '$format'")" = "$empreinte" ] \
                || { echo "ECART $m $ref"; echo "FIN-VM-KO $m"; return 1; }
            log "[$m] image OK : $ref"
        done
        echo "FIN-VM-OK $m"
    } >> "$LOGS/$m-prep.log" 2>&1
}

for m in "${VM_LIST[@]}"; do
    vmssh "$m" "true" 2>/dev/null || fail "[$m] injoignable — lancer create-bench.sh d'abord"
    # Journal cumulatif : les exécutions précédentes ne sont plus effacées
    # (preuve de l'installation d'origine) ; on cherche le résultat sous le
    # marqueur de l'exécution courante.
    printf '\n%s\n' "$RUN_MARK" >> "$LOGS/$m-prep.log"
    prep_vm "$m" &
done
wait || true
for m in "${VM_LIST[@]}"; do
    awk -v mark="$RUN_MARK" '$0 == mark { depuis = 1; next } depuis' "$LOGS/$m-prep.log" \
        | grep -q "FIN-VM-OK $m" || fail "[$m] préparation incomplète (cf. $LOGS/$m-prep.log)"
    log "[$m] Docker + 6 images : OK"
done

# ----------------------------------------------- 3. portail factice (m1) ----
vmscp m1 "$REPO/tools/bench/portail-mock.py"
cat > /tmp/opencode/amane-portail-mock.service <<'UNIT'
[Unit]
Description=AMANE banc — portail editeur factice (A-00)
After=network.target

[Service]
User=etudiant
ExecStart=/usr/bin/python3 /home/etudiant/portail-mock.py --port 5173 --state /home/etudiant/portail/etat.json --log /home/etudiant/portail/serveur.log
Restart=always

[Install]
WantedBy=multi-user.target
UNIT
vmscp m1 /tmp/opencode/amane-portail-mock.service
vmssh m1 "sudo mv ~/amane-portail-mock.service /etc/systemd/system/ \
          && sudo systemctl daemon-reload \
          && sudo systemctl enable --now amane-portail-mock >/dev/null" \
    && log "portail factice actif sur m1 (10.77.0.11:5173)"
# Le service garde son code en mémoire : il faut le relancer après une mise à
# jour. Son état (fondateur désigné) n'est jamais remis à zéro ici.
vmssh m1 "sudo systemctl restart amane-portail-mock"
attendre "portail factice" 30 m1 "curl -fs -o /dev/null http://10.77.0.11:5173/"

# ---------------------------------------------------------------- 4. pile ----
# /patroni (et non /) : Patroni répond 503 sur / à un réplica ; /patroni rend
# le rôle sur tous les membres.
ROLE_PATRONI="docker exec amane-postgresql python3 -c \"import urllib.request,json;print(json.load(urllib.request.urlopen('http://localhost:8008/patroni',timeout=5))['role'])\""

deposer() {
    local m=$1
    vmssh "$m" "mkdir -p ~/amane-pme"
    scp -P "${PORT_SSH[$m]}" "${SSH_OPTS[@]}" "$PILE/compose.yml" "etudiant@127.0.0.1:amane-pme/docker-compose.yml"
    scp -P "${PORT_SSH[$m]}" "${SSH_OPTS[@]}" "$PILE/.env-$m" "etudiant@127.0.0.1:amane-pme/.env"
    log "[$m] compose + .env déposés"
}

lancer() {
    vmssh "$1" "cd ~/amane-pme && docker compose up -d --pull never" > "$LOGS/$1-up.log" 2>&1
}

attendre_machine() {
    local m=$1
    attendre "[$m] amane-init terminé" 720 \
        "$m" "[ \"\$(docker inspect -f '{{.State.Status}} {{.State.ExitCode}}' amane-init)\" = 'exited 0' ]"
    attendre "[$m] etcd sain" 720 \
        "$m" "[ \"\$(docker inspect -f '{{.State.Health.Status}}' amane-etcd)\" = healthy ]"
    attendre "[$m] PostgreSQL a un rôle" 900 \
        "$m" "$ROLE_PATRONI | grep -Eq '^(primary|leader|master|replica|standby|secondary)\$'"
}

for m in "${VM_LIST[@]}"; do deposer "$m"; done

if [ "$SIMULTANE" = oui ]; then
    for m in "${VM_LIST[@]}"; do
        vmssh "$m" "! docker volume ls -q | grep -q etcd" \
            || fail "[$m] déjà installée : --simultane exige un banc neuf (destroy-bench.sh puis create-bench.sh)"
    done
    log "installation simultanée des trois machines"
    declare -A PIDS
    for m in "${VM_LIST[@]}"; do lancer "$m" & PIDS[$m]=$!; done
    for m in "${VM_LIST[@]}"; do
        wait "${PIDS[$m]}" || fail "[$m] docker compose up en échec (cf. $LOGS/$m-up.log)"
    done
    for m in "${VM_LIST[@]}"; do attendre_machine "$m"; done
else
    for m in "${VM_LIST[@]}"; do
        lancer "$m" || fail "[$m] docker compose up en échec (cf. $LOGS/$m-up.log)"
        attendre_machine "$m"
    done
fi

# Un seul cluster, quel que soit l'ordre d'installation.
for m in "${VM_LIST[@]}"; do
    attendre "[$m] voit trois membres etcd démarrés" 300 \
        "$m" "[ \$(docker exec amane-etcd etcdctl member list | grep -c ', started, ') = 3 ]"
done

log "déploiement terminé (version $VERSION) : lancer tools/bench/verify-bench.sh"
