import logging

from rest_framework import viewsets
from rest_framework.decorators import action
from rest_framework.response import Response

from api.permissions import IsStaffUser

from .models import Tenant
from .serializers import TenantSerializer

logger = logging.getLogger(__name__)


def reponse_rotation(tenant) -> Response:
    """Réponse commune aux deux routes de rotation du jeton (S2b)."""
    return Response({
        'registration_token': str(tenant.registration_token),
        'ancien_valide_jusqu_au': tenant.ancien_jeton_expire_le.isoformat(),
    })


class TenantViewSet(viewsets.ModelViewSet):
    """CRUD des tenants — `/api/tenants/` — voir CONTRAT-API.md section 2.

    Réservé aux comptes éditeur (staff). Sans cette permission explicite, le
    `IsAuthenticated` par défaut de REST_FRAMEWORK laisserait un compte PME
    — que n'importe qui peut créer via `POST /api/auth/register/` — lister et
    supprimer les tenants des autres. L'espace PME passe par `/api/tenants/me/`.
    """

    permission_classes = [IsStaffUser]
    queryset = Tenant.objects.all()
    serializer_class = TenantSerializer

    @action(detail=True, methods=['post'], url_path='regenerer-jeton')
    def regenerer_jeton(self, request, pk=None):
        """`POST /api/tenants/<id>/regenerer-jeton/` — remplace le jeton
        d'enregistrement (S2b) ; l'ancien reste accepté 7 jours."""
        tenant = self.get_object()
        tenant.regenerer_jeton()
        logger.warning("Jeton d'enregistrement régénéré par l'éditeur %s pour le tenant %s",
                       request.user.username, tenant.pk)
        return reponse_rotation(tenant)
