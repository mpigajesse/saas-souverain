"""Limites de tentatives du portail (S1, `BUGS_ET_CORRECTIFS_SECURITE.md`).

Deux mécanismes :

- **par adresse IP**, sur les routes publiques (connexion, inscription, routes
  authentifiées par le jeton d'enregistrement d'un tenant) : classes de
  throttling DRF, taux dans `REST_FRAMEWORK['DEFAULT_THROTTLE_RATES']`. L'IP
  est celle de la connexion, sauf si elle vient d'un proxy de confiance
  (`PROXYS_DE_CONFIANCE`) : on prend alors la dernière entrée de
  `X-Forwarded-For`, celle que ce proxy a ajoutée — ou, derrière
  `PROXYS_AMONT` proxys de plus (Caddy en TLS devant nginx, S3b), l'entrée
  ajoutée par le premier d'entre eux ;
- **par compte**, sur la connexion : au-delà de `ECHECS_MAX_COMPTE` échecs en
  `FENETRE_COMPTE_S` secondes, le compte est refusé quelle que soit l'IP
  (attaque répartie sur plusieurs adresses). Seuls les échecs comptent : une
  connexion réussie ne consomme rien et remet le compteur à zéro.

Les compteurs vivent dans le cache Django (mémoire locale du processus par
défaut : un seul processus `runserver` aujourd'hui ; avec plusieurs workers,
il faudra un cache partagé).
"""
import hashlib
import ipaddress
import math

from django.conf import settings
from django.core.cache import cache
from rest_framework.exceptions import Throttled
from rest_framework.throttling import SimpleRateThrottle
from rest_framework.views import exception_handler

ECHECS_MAX_COMPTE = 10
FENETRE_COMPTE_S = 15 * 60


def _depuis_proxy_de_confiance(adresse: str) -> bool:
    try:
        ip = ipaddress.ip_address(adresse)
    except ValueError:
        return False
    for reseau in getattr(settings, 'PROXYS_DE_CONFIANCE', []):
        try:
            if ip in ipaddress.ip_network(reseau, strict=False):
                return True
        except ValueError:
            continue
    return False


def ip_appelant(request) -> str:
    """Adresse du client pour les limites. `X-Forwarded-For` est fourni par le
    client et donc falsifiable : on ne le lit que derrière un proxy de
    confiance, et seulement sa dernière entrée (ajoutée par ce proxy)."""
    distante = request.META.get('REMOTE_ADDR', '') or ''
    transfere = request.META.get('HTTP_X_FORWARDED_FOR', '')
    if transfere and _depuis_proxy_de_confiance(distante):
        entrees = [e.strip() for e in transfere.split(',')]
        # Chaque proxy en amont de nginx (Caddy, S3b) ajoute une entrée de
        # plus : le client est autant de rangs avant la fin, jamais plus loin
        # (ce qui précède vient du client et reste falsifiable).
        rang = 1 + max(0, int(getattr(settings, 'PROXYS_AMONT', 0)))
        if len(entrees) >= rang and entrees[-rang]:
            return entrees[-rang]
        if entrees[-1]:
            return entrees[-1]
    return distante


class _LimiteParIP(SimpleRateThrottle):
    """Limite par adresse IP, que l'appelant soit authentifié ou non."""

    def get_ident(self, request):
        return ip_appelant(request)

    def get_cache_key(self, request, view):
        return self.cache_format % {'scope': self.scope, 'ident': self.get_ident(request)}


class LimiteConnexion(_LimiteParIP):
    scope = 'connexion'


class LimiteInscription(_LimiteParIP):
    scope = 'inscription'


class LimiteJetonPme(_LimiteParIP):
    """Annonce des machines et état du cluster (jeton d'enregistrement)."""
    scope = 'jeton_pme'


class LimiteTelechargementPme(_LimiteParIP):
    """Téléchargement de la pile et de l'image du nœud par les installeurs."""
    scope = 'telechargement_pme'


def gestionnaire_exceptions(exc, context):
    """Gestionnaire DRF par défaut, avec un message en français pour les
    limites de tentatives (la console affiche `detail` tel quel)."""
    reponse = exception_handler(exc, context)
    if isinstance(exc, Throttled) and reponse is not None:
        attente = f' Réessayez dans {math.ceil(exc.wait)} s.' if exc.wait else ' Réessayez plus tard.'
        reponse.data = {'detail': 'Trop de tentatives.' + attente}
    return reponse


def _cle_compte(identifiant: str) -> str:
    # Empreinte : le nom saisi (quelconque, contrôlé par l'appelant) ne
    # devient jamais une clé de cache brute.
    empreinte = hashlib.sha256(identifiant.strip().lower().encode()).hexdigest()
    return f'amane:connexion:echecs:{empreinte}'


def compte_bloque(identifiant: str) -> bool:
    return bool(identifiant) and cache.get(_cle_compte(identifiant), 0) >= ECHECS_MAX_COMPTE


def noter_echec(identifiant: str) -> None:
    if not identifiant:
        return
    cle = _cle_compte(identifiant)
    # `add` pose le compteur et sa durée au premier échec ; la fenêtre court
    # depuis ce premier échec (elle n'est pas prolongée par les suivants).
    if not cache.add(cle, 1, FENETRE_COMPTE_S):
        try:
            cache.incr(cle)
        except ValueError:  # expiré entre `add` et `incr`
            cache.add(cle, 1, FENETRE_COMPTE_S)


def effacer_echecs(identifiant: str) -> None:
    if identifiant:
        cache.delete(_cle_compte(identifiant))
