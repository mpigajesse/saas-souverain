import uuid
from datetime import timedelta

from django.conf import settings
from django.contrib.auth.models import User
from django.core.exceptions import ValidationError
from django.db import models
from django.db.models import Q
from django.utils import timezone

# Après une rotation du jeton d'enregistrement (S2b), l'ancien reste accepté
# le temps de relancer l'installeur sur chaque machine de la PME.
DUREE_RECOUVREMENT_JETON = timedelta(days=7)


def maillage_par_defaut() -> bool:
    """Réseau des nouveaux tenants (F2b, réglage `MAILLAGE_WIREGUARD`)."""
    return bool(getattr(settings, 'MAILLAGE_WIREGUARD', False))


class TenantQuerySet(models.QuerySet):

    def par_jeton(self, jeton):
        """Tenants actifs dont le jeton d'enregistrement est `jeton` : le jeton
        courant, ou l'ancien pendant sa période de recouvrement."""
        return self.filter(is_active=True).filter(
            Q(registration_token=jeton)
            | Q(ancien_registration_token=jeton, ancien_jeton_expire_le__gt=timezone.now())
        )


class Tenant(models.Model):
    id = models.UUIDField(primary_key=True, default=uuid.uuid4, editable=False)
    registration_token = models.UUIDField(default=uuid.uuid4, unique=True, editable=False)
    # Rotation (S2b) : le jeton précédent et la fin de sa période de recouvrement.
    ancien_registration_token = models.UUIDField(null=True, blank=True, editable=False)
    ancien_jeton_expire_le = models.DateTimeField(null=True, blank=True, editable=False)
    user = models.OneToOneField(
        User,
        null=True,
        blank=True,
        on_delete=models.SET_NULL,
        related_name='tenant',
    )
    name = models.CharField(max_length=200)
    email = models.EmailField(unique=True)
    phone = models.CharField(max_length=20, blank=True)
    address = models.TextField(blank=True)
    employee_count = models.PositiveIntegerField()
    created_at = models.DateTimeField(auto_now_add=True)
    is_active = models.BooleanField(default=True)
    # F2b : etcd, PostgreSQL et Patroni joints par un tunnel WireGuard, et non
    # plus sur le réseau local. Vaut pour tout le cluster, dès sa création.
    maillage = models.BooleanField(
        default=maillage_par_defaut,
        help_text='Machines reliées par WireGuard (F2b). Non modifiable tant que des machines sont actives : '
                  'un cluster installé dans un mode ne passe pas à l\'autre.',
    )

    objects = TenantQuerySet.as_manager()

    class Meta:
        ordering = ['-created_at']

    def __str__(self) -> str:
        return self.name

    def clean(self):
        super().clean()
        # Une pile régénérée dans l'autre mode ne rejoindrait plus ses pairs.
        avant = Tenant.objects.filter(pk=self.pk).values_list('maillage', flat=True).first()
        if avant is not None and avant != self.maillage and self.devices.filter(is_active=True).exists():
            raise ValidationError({'maillage': 'Des machines de ce tenant sont actives : mode du cluster non modifiable.'})

    def regenerer_jeton(self, duree=DUREE_RECOUVREMENT_JETON):
        """Remplace le jeton d'enregistrement (S2b). L'ancien reste accepté
        pendant `duree`, le temps de relancer l'installeur sur chaque machine ;
        un jeton plus ancien encore cesse aussitôt d'être valable."""
        self.ancien_registration_token = self.registration_token
        self.ancien_jeton_expire_le = timezone.now() + duree
        self.registration_token = uuid.uuid4()
        self.save(update_fields=['registration_token', 'ancien_registration_token', 'ancien_jeton_expire_le'])

    @property
    def etat_cluster(self):
        """Pire état du cluster remonté par les serveurs en ligne (étape 2d) :
        « perdu », « sous_le_seuil » ou « sain » ; None sans remontée récente.
        Un nœud hors ligne depuis plus de 2 minutes n'est pas pris en compte."""
        from datetime import timedelta

        from django.utils import timezone

        recents = self.devices.filter(
            is_active=True, node_kind='serveur', last_seen__gte=timezone.now() - timedelta(minutes=2),
        ).exclude(etat_quorum='').values_list('etat_quorum', flat=True)
        for etat in ('perdu', 'sous_le_seuil', 'sain'):
            if etat in recents:
                return etat
        return None

    @property
    def etat_recuperation(self):
        """Récupération de la DEK (étape 8, ADR-010), pire état remonté par les
        serveurs actifs : « dek_differente » (cluster réinstallé, sauvegardes
        suspendues), « non_configuree », « reportee » ou « configuree » ; None
        sans remontée. L'état est commun au cluster (base `amane`)."""
        etats = set(self.devices.filter(is_active=True, node_kind='serveur')
                    .exclude(recuperation='').values_list('recuperation', flat=True))
        for etat in ('dek_differente', 'non_configuree', 'reportee', 'configuree'):
            if etat in etats:
                return etat
        return None

    @property
    def echeance_licence(self) -> dict:
        """Échéance de la licence (D-02b) : `etat` vaut `aucune`, `valide`,
        `j30`, `j7` ou `expiree`. Même règle que l'annonce des machines (D-02) :
        `expires_at` est le dernier jour valide, une licence sans date
        n'expire pas, et une licence valide l'emporte sur une expirée."""
        aujourd_hui = timezone.localdate()
        actives = list(self.licenses.filter(is_active=True))
        if not actives:
            return {'etat': 'aucune', 'expire_le': None, 'jours_restants': None}
        valides = [l for l in actives if l.expires_at is None or l.expires_at >= aujourd_hui]
        if any(l.expires_at is None for l in valides):
            return {'etat': 'valide', 'expire_le': None, 'jours_restants': None}
        if valides:
            echeance = max(l.expires_at for l in valides)
            jours = (echeance - aujourd_hui).days
            etat = 'j7' if jours <= 7 else 'j30' if jours <= 30 else 'valide'
            return {'etat': etat, 'expire_le': echeance, 'jours_restants': jours}
        echeance = max(l.expires_at for l in actives)
        return {'etat': 'expiree', 'expire_le': echeance,
                'jours_restants': (echeance - aujourd_hui).days}

    @property
    def licence_status(self):
        """Retourne un dict avec l'état de conformité licence."""
        active_license = self.licenses.filter(is_active=True).order_by('-created_at').first()
        # Un témoin etcd ne consomme pas de poste (ADR-005).
        active_devices = self.devices.filter(is_active=True).exclude(node_kind='temoin').count()
        if active_license is None:
            return {'ok': False, 'reason': 'no_license', 'used': active_devices, 'total': 0}
        return {
            'ok': active_devices <= active_license.seats,
            'reason': 'over_limit' if active_devices > active_license.seats else None,
            'used': active_devices,
            'total': active_license.seats,
            'plan': active_license.get_plan_display(),
        }
