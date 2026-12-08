#!/usr/bin/env bash
# Publie les images de la pile PME dans le registre de l'éditeur et les épingle
# par digest (refonte V3, ADR-005 décision 3).
#
# Usage : bash scripts/publier-pile.sh [registre]   (défaut : localhost:5001)
#
# Pour chaque image : récupération (upstream) ou construction (orchestrateur),
# étiquetage sous <registre>/amane/<nom>, envoi au registre, puis lecture du
# digest attribué par le registre. Écrit media/node-images/pile.json, lu par le
# portail (tenants/pile.py) : les compose générés ne référencent les images que
# par ce digest, jamais par un tag. Sans ce manifeste, le portail refuse de
# générer la pile.
#
# Variables facultatives :
#   IMAGE_NOEUD           image locale du nœud (défaut ss-node:latest,
#                         construite par spike/build-node.ps1)
#   IMAGE_ORCHESTRATEUR   image locale de l'orchestrateur (défaut : construite
#                         ici depuis orchestrator-go/)
set -euo pipefail
export MSYS_NO_PATHCONV=1
cd "$(dirname "$0")/.."

REGISTRE="${1:-localhost:5001}"
SORTIE="media/node-images/pile.json"

if [ -z "${IMAGE_ORCHESTRATEUR:-}" ]; then
    echo "Construction de l'orchestrateur (orchestrator-go/)..."
    docker build -q -t amane-orchestrator:latest orchestrator-go >/dev/null
    IMAGE_ORCHESTRATEUR=amane-orchestrator:latest
fi

# Ce que les images publiées savent faire (étiquette de chacune, 1 si elle est
# antérieure) : le portail n'emploie dans la pile que les options connues de toutes.
niveau_de() {
    local n
    n=$(docker image inspect -f '{{index .Config.Labels "fr.amane.niveau"}}' "$1" 2>/dev/null || true)
    case "$n" in ''|*[!0-9]*) n=1 ;; esac
    echo "$n"
}
NIVEAU=$(niveau_de "$IMAGE_ORCHESTRATEUR")
NIVEAU_NOEUD=$(niveau_de "${IMAGE_NOEUD:-ss-node:latest}")
if [ "$NIVEAU_NOEUD" -lt "$NIVEAU" ]; then
    echo "ATTENTION : l'image du nœud est ancienne (niveau ${NIVEAU_NOEUD}, orchestrateur ${NIVEAU})." >&2
    echo "  Pile générée au niveau ${NIVEAU_NOEUD} : en root et sans maillage. Reconstruire" >&2
    echo "  le nœud (spike/build-node.ps1), puis relancer ce script." >&2
    NIVEAU=$NIVEAU_NOEUD
fi

# nom logique | image source | à tirer d'un registre public (oui/non)
IMAGES="
noeud|${IMAGE_NOEUD:-ss-node:latest}|non
orchestrateur|${IMAGE_ORCHESTRATEUR}|non
postgresql|ghcr.io/zalando/spilo-17:4.0-p3|oui
etcd|quay.io/coreos/etcd:v3.5.5|oui
haproxy|haproxy:3.0-alpine|oui
pgadmin|dpage/pgadmin4:8|oui
"

declare -A REFS
while IFS='|' read -r nom source tirer; do
    [ -z "$nom" ] && continue
    echo "── ${nom} : ${source}"
    if [ "$tirer" = "oui" ]; then
        docker pull -q "$source" >/dev/null
    elif ! docker image inspect "$source" >/dev/null 2>&1; then
        echo "ERREUR : image locale ${source} absente (voir l'en-tête du script)." >&2
        exit 1
    fi
    cible="${REGISTRE}/amane/${nom}:publiee"
    docker tag "$source" "$cible"
    if ! docker push -q "$cible" >/dev/null; then
        echo "ERREUR : envoi de ${cible} refusé." >&2
        echo "  « server gave HTTP response to HTTPS client » : ce Docker n'accepte pas un" >&2
        echo "  registre HTTP, même local (constaté avec Docker Desktop 29). Ajouter" >&2
        echo "  \"insecure-registries\": [\"${REGISTRE}\"] à sa configuration, puis le redémarrer." >&2
        echo "  « 403 » : le port 5000 est en lecture seule, publier sur localhost:5001." >&2
        exit 1
    fi
    # Le digest fait foi tel que le REGISTRE l'a enregistré. Celui que donne
    # `docker image inspect` peut désigner l'index multi-architecture d'origine
    # alors que seule la plateforme locale a été poussée : la PME obtiendrait
    # alors « manifest unknown » (constaté à l'essai de l'étape 2b).
    digest=$(curl -fsSI \
        -H "Accept: application/vnd.oci.image.index.v1+json, application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.docker.distribution.manifest.v2+json" \
        "http://${REGISTRE}/v2/amane/${nom}/manifests/publiee" \
        | tr -d '\r' | awk -F': ' 'tolower($1) == "docker-content-digest" {print $2}')
    if [ -z "$digest" ]; then
        echo "ERREUR : digest introuvable pour ${cible}." >&2
        exit 1
    fi
    REFS[$nom]="amane/${nom}@${digest}"
    echo "   ${REFS[$nom]}"
done <<< "$IMAGES"

mkdir -p "$(dirname "$SORTIE")"
{
    printf '{\n  "publie_le": "%s",\n  "registre": "%s",\n  "niveau": %s,\n  "images": {\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$REGISTRE" "$NIVEAU"
    premier=1
    for nom in noeud orchestrateur postgresql etcd haproxy pgadmin; do
        [ $premier = 1 ] || printf ',\n'
        premier=0
        printf '    "%s": "%s"' "$nom" "${REFS[$nom]}"
    done
    printf '\n  }\n}\n'
} > "$SORTIE"
echo
echo "Manifeste écrit : ${SORTIE} (niveau ${NIVEAU})"
