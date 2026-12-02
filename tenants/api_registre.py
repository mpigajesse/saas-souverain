"""Accès des PME au registre d'images de l'éditeur (REG-01, S4).

Le registre Docker n'a pas d'authentification propre et contient les images de
TOUS les éditeurs tiers. Le proxy TLS (`proxy-tls/Caddyfile`, `forward_auth`)
interroge cette vue avant chaque requête : 200 laisse passer, tout autre code
est rendu tel quel à Docker.

Identifiants (HTTP Basic, ceux que `docker login` envoie) : l'identifiant du
tenant et son jeton d'enregistrement — le secret dont l'installeur dispose
déjà, et que la rotation (S2b) révoque. Un tenant ne lit que :

- les images de la pile AMANE (`pile.json`) et celle du nœud ;
- l'image de l'application hébergée rattachée à sa licence active.

Pas de limite par IP ici : un seul `docker compose pull` fait des centaines de
requêtes (une par couche), et le jeton est un UUID aléatoire (122 bits) qu'on
ne devine pas par essais.
"""
import base64
import binascii
import re
import uuid

from django.http import HttpResponse
from django.views.decorators.http import require_safe

from .models import Tenant
from .pile import PileNonPubliee, images_pile
from .services import application_du_tenant

# Chemins que `docker pull` utilise, et eux seuls : ni `_catalog`, ni
# `tags/list`, ni envoi. Aucun `%` ni segment `.` ou `..` dans le chemin : le
# registre ne peut pas lire un autre dépôt que celui-ci. `referrers` (OCI 1.1 :
# signatures, attestations) est demandé par Docker 29 à chaque image ; un refus
# y fait échouer le téléchargement, alors qu'un 404 du registre est normal.
_LECTURE = re.compile(
    r'^/v2/(?P<depot>[a-z0-9][a-z0-9._-]*(?:/[a-z0-9][a-z0-9._-]*)*)/'
    r'(?:manifests/(?:sha256:[0-9a-f]{64}|[A-Za-z0-9_][A-Za-z0-9._-]{0,127})'
    r'|blobs/sha256:[0-9a-f]{64}'
    r'|referrers/sha256:[0-9a-f]{64}(?:\?artifactType=[A-Za-z0-9%._+&=/-]*)?)\Z'
)

# Image du nœud AMANE publiée par `spike/build-node.ps1`.
DEPOT_NOEUD = 'ss-node'


def _tenant(request):
    """Tenant des identifiants Basic, ou None."""
    schema, _, valeur = request.META.get('HTTP_AUTHORIZATION', '').partition(' ')
    if schema.lower() != 'basic':
        return None
    try:
        clair = base64.b64decode(valeur.strip(), validate=True).decode('utf-8')
        identifiant, _, jeton = clair.partition(':')
        identifiant, jeton = uuid.UUID(identifiant), uuid.UUID(jeton)
    except (binascii.Error, ValueError):
        return None
    return Tenant.objects.par_jeton(jeton).filter(pk=identifiant).first()


def depots_autorises(tenant) -> set:
    """Dépôts du registre que ce tenant peut lire."""
    try:
        references = list(images_pile('').values())
    except PileNonPubliee:
        references = []
    manifeste = application_du_tenant(tenant)
    if manifeste:
        references.append(manifeste['image'])
    return {DEPOT_NOEUD} | {ref.lstrip('/').split('@', 1)[0] for ref in references}


def _reponse(code, texte=''):
    reponse = HttpResponse(texte, status=code, content_type='text/plain; charset=utf-8')
    reponse['Cache-Control'] = 'no-store'
    reponse['Docker-Distribution-Api-Version'] = 'registry/2.0'
    return reponse


@require_safe
def acces_registre(request):
    """`GET /api/registre/acces/` — requête d'origine décrite par le proxy
    dans `X-Forwarded-Method` et `X-Forwarded-Uri`."""
    tenant = _tenant(request)
    if tenant is None:
        reponse = _reponse(401, 'Identifiants du tenant requis.')
        # C'est ce défi qui fait envoyer ses identifiants au client Docker.
        reponse['WWW-Authenticate'] = 'Basic realm="Registre AMANE"'
        return reponse

    if request.META.get('HTTP_X_FORWARDED_METHOD', '') not in ('GET', 'HEAD'):
        return _reponse(403, 'Registre en lecture seule.')
    uri = request.META.get('HTTP_X_FORWARDED_URI', '')
    if uri in ('/v2', '/v2/'):  # sonde de version, vérifiée par `docker login`
        return _reponse(200)
    demande = _LECTURE.match(uri)
    if demande is None or demande['depot'] not in depots_autorises(tenant):
        return _reponse(403, 'Image non autorisée pour ce tenant.')
    return _reponse(200)
