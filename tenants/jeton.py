"""Jeton d'enregistrement d'un tenant reçu par les routes de la voie PME (S2a).

Les machines d'une PME n'ont pas de session éditeur : elles s'authentifient
par le jeton d'enregistrement de leur tenant. Il voyage dans l'en-tête
`Authorization: Bearer <jeton>`, jamais dans l'URL : une URL finit dans les
journaux d'accès (nginx, proxys), dans l'historique du shell et dans les
messages d'erreur.

Le paramètre `?token=` reste accepté pendant la transition (piles et images
d'orchestrateur déjà installées), avec un avertissement journalisé — sans le
jeton.
"""
import logging

logger = logging.getLogger(__name__)

_PREFIXE = 'bearer '


def jeton_enregistrement(request) -> str:
    """Jeton de l'en-tête `Authorization: Bearer`, sinon de `?token=`
    (déprécié) ; chaîne vide s'il n'y en a pas."""
    entete = request.META.get('HTTP_AUTHORIZATION', '')
    if entete[:len(_PREFIXE)].lower() == _PREFIXE:
        return entete[len(_PREFIXE):].strip()
    jeton = request.GET.get('token', '').strip()
    if jeton:
        logger.warning(
            "Jeton d'enregistrement reçu dans l'URL (%s) : déprécié, "
            "utiliser l'en-tête Authorization: Bearer",
            request.path,
        )
    return jeton
