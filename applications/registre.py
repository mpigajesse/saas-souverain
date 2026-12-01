"""Présence d'une image dans le registre de l'éditeur AMANE.

Une application n'est validée que si son image, épinglée par digest, peut
effectivement être tirée par les machines des PME : on interroge l'API v2 du
registre (`HEAD /v2/<dépôt>/manifests/<digest>`).
"""
import logging
import urllib.error
import urllib.request

from django.conf import settings

logger = logging.getLogger(__name__)

# Les formats de manifeste qu'un registre peut servir pour un digest.
_ACCEPT = ', '.join([
    'application/vnd.oci.image.index.v1+json',
    'application/vnd.oci.image.manifest.v1+json',
    'application/vnd.docker.distribution.manifest.list.v2+json',
    'application/vnd.docker.distribution.manifest.v2+json',
])


class RegistreInjoignable(RuntimeError):
    """Le registre n'a pas donné de réponse exploitable : injoignable, accès
    refusé (401/403), erreur serveur (5xx) ou redirection. C'est une panne
    d'infrastructure (503), jamais une image absente (409)."""


class _SansRedirection(urllib.request.HTTPRedirectHandler):
    """Ne suit aucune redirection : le HEAD d'un manifeste par digest n'a
    aucune raison légitime d'être renvoyé ailleurs, et suivre une redirection
    ferait interroger par le portail une adresse choisie par le registre
    (169.254.169.254, service interne : SSRF, D-06). La 3xx remonte alors en
    `HTTPError`."""

    def redirect_request(self, req, fp, code, msg, headers, newurl):
        logger.warning('Registre : redirection %s vers %s refusée (%s)', code, newurl, req.full_url)
        return None


_OUVREUR = urllib.request.build_opener(_SansRedirection)


def _candidats() -> list[str]:
    # Mêmes adresses que `dashboard.api_images` : nom de service compose dans
    # un conteneur, `localhost` en `runserver` sur l'hôte.
    port = getattr(settings, 'REGISTRY_PORT', '5000')
    return [
        getattr(settings, 'REGISTRY_INTERNAL_URL', 'http://registry:5000'),
        f'http://localhost:{port}',
    ]


def image_presente(image: str) -> bool:
    """`dépôt@sha256:…` est-il publié dans le registre ? `True` sur 2xx,
    `False` sur 404 ; toute autre issue lève `RegistreInjoignable` avec le
    motif de chaque adresse essayée."""
    depot, digest = image.split('@', 1)
    echecs = []
    for base in _candidats():
        url = f"{base.rstrip('/')}/v2/{depot}/manifests/{digest}"
        requete = urllib.request.Request(url, method='HEAD', headers={'Accept': _ACCEPT})
        try:
            with _OUVREUR.open(requete, timeout=3) as reponse:
                if 200 <= reponse.status < 300:
                    return True
                echecs.append(f'{base} : HTTP {reponse.status}')
        except urllib.error.HTTPError as e:
            e.close()
            if e.code == 404:
                return False
            motif = ' (redirection refusée)' if 300 <= e.code < 400 else ''
            echecs.append(f'{base} : HTTP {e.code}{motif}')
        except (urllib.error.URLError, TimeoutError, OSError):
            echecs.append(f'{base} : injoignable')
    raise RegistreInjoignable(' ; '.join(echecs) or 'registre injoignable')
