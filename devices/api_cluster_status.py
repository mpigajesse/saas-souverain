import uuid

from rest_framework.decorators import api_view, permission_classes, throttle_classes
from rest_framework.permissions import AllowAny
from rest_framework.response import Response

from api.limites import LimiteJetonPme
from tenants.jeton import jeton_enregistrement
from tenants.models import Tenant


@api_view(['GET'])
@permission_classes([AllowAny])
@throttle_classes([LimiteJetonPme])
def cluster_status(request):
    """
    Renvoie l'état du cluster pour un tenant via son token de licence.
    Utilisé par l'amorçage des machines PME (`orchestrator init`) : les IP des
    machines déjà installées, serveurs et témoins, servent à rejoindre le
    cluster etcd sur le réseau local (ADR-005).

    GET /api/devices/cluster-status/   (en-tête Authorization: Bearer <REGISTRATION_TOKEN>)

    Réponse :
      {
        "tenant_name": "MPJ",
        "node_count": 1,
        "active_nodes": [
          {"hostname": "kali", "node_addr": "192.168.200.130:9001", "node_role": "primary",
           "node_kind": "serveur", "os": "linux"}
        ]
      }
    """
    token_raw = jeton_enregistrement(request)
    if not token_raw:
        return Response({'error': 'Jeton manquant (en-tête Authorization: Bearer).'}, status=400)

    try:
        uuid.UUID(token_raw)
    except ValueError:
        return Response({'error': 'Format UUID invalide.'}, status=400)

    try:
        tenant = Tenant.objects.get(registration_token=token_raw, is_active=True)
    except Tenant.DoesNotExist:
        return Response({'error': 'Token invalide ou tenant inactif.'}, status=403)

    devices = list(
        tenant.devices
        .filter(is_active=True)
        .values('node_addr', 'node_role', 'node_kind', 'hostname', 'os')
        .order_by('node_role')  # primary avant standby
    )

    return Response({
        'tenant_name': tenant.name,
        'node_count': len(devices),
        'active_nodes': devices,
    })
