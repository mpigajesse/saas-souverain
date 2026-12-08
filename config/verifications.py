"""Vérifications au démarrage du portail (`migrate`, lancé par le conteneur).

La bascule HTTPS (S3c) touche plusieurs réglages : en oublier un laisserait un
jeton ou une sauvegarde passer en clair sans que rien ne le montre. Le portail
refuse donc de démarrer dans un état à moitié basculé.
"""
from django.conf import settings
from django.core.checks import Error, Tags, register


@register(Tags.security)
def https_complet(app_configs, **kwargs):
    if not settings.HTTPS_SEUL:
        return []
    manques = []
    if not settings.RELAY_URL.startswith('https://'):
        manques.append(('RELAY_URL', f'le relais serait joint en clair ({settings.RELAY_URL}) : https://<hôte>:8443'))
    if not settings.SECURE_SSL_HOST:
        manques.append(('AMANE_HOTE_TLS', "adresse de l'éditeur inconnue : impossible de rediriger vers le HTTPS"))
    if not settings.REGISTRE_TLS:
        manques.append(('REGISTRE_TLS', 'les images seraient lues en clair et sans identifiants'))
    if not (settings.SESSION_COOKIE_SECURE and settings.CSRF_COOKIE_SECURE):
        manques.append(('SESSION_COOKIE_SECURE, CSRF_COOKIE_SECURE', 'la session pourrait partir en clair'))
    if settings.PROXYS_AMONT < 1:
        manques.append(('PROXYS_AMONT', 'tous les clients partageraient les mêmes limites de tentatives'))
    return [Error(f'HTTPS_SEUL est actif mais {reglage} ne suit pas : {raison}.',
                  hint='Corriger ou retirer ce réglage du .env (voir .env.example, « Bascule HTTPS »).',
                  id=f'amane.E{n:03d}')
            for n, (reglage, raison) in enumerate(manques, 1)]
