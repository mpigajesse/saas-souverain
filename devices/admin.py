from django.contrib import admin
from .models import AnnonceMaillage, Device, ReservationAmorcage


@admin.register(Device)
class DeviceAdmin(admin.ModelAdmin):
    list_display = ['hostname', 'tenant', 'os', 'is_active', 'last_seen', 'registered_at']
    list_filter = ['is_active', 'os']
    search_fields = ['hostname', 'installation_id', 'tenant__name']
    readonly_fields = ['id', 'registered_at', 'last_seen']
    raw_id_fields = ['tenant']


@admin.register(ReservationAmorcage)
class ReservationAmorcageAdmin(admin.ModelAdmin):
    """Supprimer la réservation d'un premier serveur abandonné permet d'en
    désigner un autre (ADR-012). Lecture seule pour le reste."""
    list_display = ['adresse', 'hostname', 'tenant', 'node_kind', 'premier_serveur', 'creee_le', 'vue_le']
    list_filter = ['premier_serveur', 'node_kind']
    search_fields = ['adresse', 'hostname', 'tenant__name']

    def has_add_permission(self, request):
        return False

    def has_change_permission(self, request, obj=None):
        return False


@admin.register(AnnonceMaillage)
class AnnonceMaillageAdmin(admin.ModelAdmin):
    """Consultation et suppression seulement : une annonce ne se fabrique pas
    sans le code de cluster. Les supprimer toutes permet à une PME qui a tout
    perdu de réinstaller une première machine ; les autres se réannoncent."""
    list_display = ['cle', 'tenant', 'publiee_le']
    search_fields = ['tenant__name']

    def has_add_permission(self, request):
        return False

    def has_change_permission(self, request, obj=None):
        return False
