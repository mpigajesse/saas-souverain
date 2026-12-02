"""Espace PME — `/api/tenants/me/...` — voir CONTRAT-API.md section 3.

Toutes les vues sont réservées aux comptes non-staff rattachés à un tenant
(`api.permissions.IsTenantUser` → 403 sinon). La logique métier vit dans
`tenants.services` : on ne la réécrit pas, on l'appelle.
"""
import logging

from django.conf import settings
from django.utils.text import slugify
from rest_framework.decorators import api_view, permission_classes
from rest_framework.response import Response

from api.permissions import IsTenantUser
from applications.serializers import ApplicationResumeSerializer
from devices.serializers import DeviceSerializer
from licenses.serializers import LicenseSerializer

from .pile import PileNonPubliee
from .serializers import TenantSerializer
from .views import reponse_rotation
from .services import (
    PGADMIN_ACTIVATION,
    PGADMIN_URL,
    TYPES_MACHINE,
    application_hebergee,
    build_bienvenue_context,
    build_compose_response,
    build_installeur_response,
    build_mon_espace_context,
)

logger = logging.getLogger(__name__)


@api_view(['POST'])
@permission_classes([IsTenantUser])
def regenerer_jeton(request):
    """`POST /api/tenants/me/jeton/regenerer/` — la PME remplace son jeton
    d'enregistrement (S2b), par exemple après une fuite. L'ancien reste
    accepté 7 jours : le temps de relancer l'installeur sur chaque machine."""
    tenant = request.user.tenant
    tenant.regenerer_jeton()
    logger.warning("Jeton d'enregistrement régénéré par la PME (tenant %s)", tenant.pk)
    return reponse_rotation(tenant)


@api_view(['GET'])
@permission_classes([IsTenantUser])
def tenant_me(request):
    tenant = request.user.tenant
    ctx = build_mon_espace_context(tenant)
    active_license = ctx['active_license']
    devices = ctx['devices']

    return Response({
        'tenant': TenantSerializer(tenant).data,
        'active_license': LicenseSerializer(active_license).data if active_license else None,
        'devices': DeviceSerializer(devices, many=True).data,
        'active_devices': devices.count(),
        # Le mot de passe pgAdmin n'est PAS connu du portail : il est généré
        # sur le réseau de la PME et affiché en fin d'installation (ADR-005).
        # pgAdmin est désactivé par défaut et n'écoute que sur la machine
        # elle-même (F1) : l'adresse est locale, pas celle du serveur.
        'pgadmin': {
            'url': PGADMIN_URL,
            'activation': PGADMIN_ACTIVATION,
            'email': f'admin@pme{slugify(tenant.name)}.com',
        },
        'besoin_temoin': ctx['besoin_temoin'],
        # Échéance de la licence et alerte associée (D-02b) : à l'expiration,
        # l'application hébergée passe en lecture seule (D-02c).
        'echeance_licence': tenant.echeance_licence,
        'etat_cluster': tenant.etat_cluster,
        # Garde-fou d'ADR-010 : « installation incomplète » tant que la
        # récupération de la DEK n'est pas configurée.
        'etat_recuperation': tenant.etat_recuperation,
        # Application externe hébergée (étape 5) : None si aucune.
        'application': (ApplicationResumeSerializer(app).data
                        if (app := application_hebergee(tenant)) else None),
        'relay_url': getattr(settings, 'RELAY_URL', 'http://localhost:8080'),
    })


@api_view(['GET'])
@permission_classes([IsTenantUser])
def tenant_onboarding(request):
    tenant = request.user.tenant
    ctx = build_bienvenue_context(tenant)
    active_license = ctx['active_license']

    return Response({
        'tenant': TenantSerializer(tenant).data,
        'active_license': LicenseSerializer(active_license).data if active_license else None,
        'active_devices': ctx['active_devices'],
        'relay_url': ctx['relay_url'],
        'downloads': {
            'compose': '/api/tenants/me/download/compose/',
            'installer_linux': '/api/tenants/me/download/installer/linux/',
            'installer_windows': '/api/tenants/me/download/installer/windows/',
            'installer_temoin_linux': '/api/tenants/me/download/installer/linux/?type=temoin',
            'installer_temoin_windows': '/api/tenants/me/download/installer/windows/?type=temoin',
        },
    })


def type_machine_demande(request):
    """Type de machine demandé (`?type=serveur|temoin`, serveur par défaut),
    ou None s'il est invalide."""
    type_machine = request.GET.get('type', 'serveur')
    return type_machine if type_machine in TYPES_MACHINE else None


def reponse_pile_non_publiee(exc):
    return Response(
        {'detail': f"Images de la pile non publiées par l'éditeur : {exc}"},
        status=503,
    )


@api_view(['GET'])
@permission_classes([IsTenantUser])
def download_compose(request):
    type_machine = type_machine_demande(request)
    if type_machine is None:
        return Response({'detail': "type doit être 'serveur' ou 'temoin'."}, status=400)
    try:
        return build_compose_response(request, request.user.tenant, type_machine)
    except PileNonPubliee as exc:
        return reponse_pile_non_publiee(exc)


@api_view(['GET'])
@permission_classes([IsTenantUser])
def download_installer(request, os_type):
    if os_type not in ('windows', 'linux'):
        return Response({'detail': "os doit être 'linux' ou 'windows'."}, status=400)
    type_machine = type_machine_demande(request)
    if type_machine is None:
        return Response({'detail': "type doit être 'serveur' ou 'temoin'."}, status=400)
    return build_installeur_response(request, request.user.tenant, os_type, type_machine)
