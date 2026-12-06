"""Boîte aux lettres du maillage WireGuard des PME (F2b).

Avant qu'etcd n'existe, les machines d'un cluster doivent s'échanger leurs clés
publiques et leurs adresses locales : le portail est leur seul lieu commun. Il
n'est PAS de confiance dans cet échange. Chaque annonce est scellée par une clé
dérivée du code de cluster, que l'administrateur recopie d'une machine à l'autre
et que l'éditeur ne connaît pas (`orchestrator-go/maillage`) : le portail range
et rend des textes opaques, qu'il ne sait ni produire ni modifier.

GET  /api/devices/maillage/                      → {"annonces": [...]}
POST /api/devices/maillage/  {"cle", "annonce"}  → {"annonces": [...]}

En-tête `Authorization: Bearer <jeton d'enregistrement>`, jamais `?token=`.
"""
import base64
import binascii
import re
import uuid

from django.db import transaction
from rest_framework.decorators import api_view, permission_classes, throttle_classes
from rest_framework.permissions import AllowAny
from rest_framework.response import Response

from api.limites import LimiteJetonPme
from tenants.models import Tenant

from .models import AnnonceMaillage

# Un jeton volé ne doit pas pouvoir remplir la base. Le maillage numérote ses
# machines jusqu'à 254.
ANNONCES_MAX = 300

_ANNONCE = re.compile(r'[A-Za-z0-9_-]{1,900}\.[A-Za-z0-9_-]{43}')


def _cle_valide(cle) -> bool:
    try:
        return isinstance(cle, str) and len(cle) == 44 and len(base64.b64decode(cle, validate=True)) == 32
    except (binascii.Error, ValueError):
        return False


@api_view(['GET', 'POST'])
@permission_classes([AllowAny])
@throttle_classes([LimiteJetonPme])
def maillage(request):
    schema, _, jeton = request.META.get('HTTP_AUTHORIZATION', '').partition(' ')
    try:
        jeton = uuid.UUID(jeton.strip()) if schema.lower() == 'bearer' else None
    except ValueError:
        jeton = None
    if jeton is None:
        return Response({'error': 'Jeton manquant ou invalide (en-tête Authorization: Bearer).'}, status=400)

    with transaction.atomic():
        # Tenant verrouillé : l'ordre de la liste départage deux machines qui
        # demandent le même numéro, il doit être le même pour toutes.
        tenant = Tenant.objects.select_for_update().par_jeton(jeton).first()
        if tenant is None:
            return Response({'error': 'Token invalide ou tenant inactif.'}, status=403)
        annonces = AnnonceMaillage.objects.filter(tenant=tenant)

        if request.method == 'POST':
            cle, annonce = request.data.get('cle'), request.data.get('annonce')
            if not _cle_valide(cle) or not isinstance(annonce, str) or not _ANNONCE.fullmatch(annonce):
                return Response({'error': 'cle ou annonce invalide.'}, status=400)
            if not annonces.filter(cle=cle, annonce=annonce).exists():
                # Remplacée, donc placée en fin de liste : une machine qui change
                # de numéro passe après celles qui l'ont déjà demandé.
                annonces.filter(cle=cle).delete()
                if annonces.count() >= ANNONCES_MAX:
                    return Response({'error': 'Trop de machines annoncées pour ce tenant.'}, status=409)
                AnnonceMaillage.objects.create(tenant=tenant, cle=cle, annonce=annonce)

        return Response({'annonces': list(annonces.order_by('id').values_list('annonce', flat=True))})
