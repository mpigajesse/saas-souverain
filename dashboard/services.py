"""Compteurs du tableau de bord éditeur (`GET /api/dashboard/stats/`)."""
from tenants.models import Tenant
from licenses.models import License
from devices.models import Device


def build_dashboard_context() -> dict:
    """Compteurs + tenants récents."""
    all_tenants = Tenant.objects.prefetch_related('licenses', 'devices').all()
    tenants_over_limit = sum(1 for t in all_tenants if not t.licence_status['ok'])
    # Échéances (D-02b) : à J-30 et J-7, et licences expirées (lecture seule).
    echeances = [t.echeance_licence['etat'] for t in all_tenants]

    stats = {
        'total_tenants': all_tenants.count(),
        'active_licenses': License.objects.filter(is_active=True).count(),
        'total_devices': Device.objects.filter(is_active=True).count(),
        'tenants_over_limit': tenants_over_limit,
        'licences_a_echeance': sum(1 for e in echeances if e in ('j30', 'j7')),
        'licences_expirees': echeances.count('expiree'),
    }
    recent_tenants = Tenant.objects.order_by('-created_at')[:5]
    return {'stats': stats, 'recent_tenants': recent_tenants}
