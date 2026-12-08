import ipaddress
import uuid
from django.db import models
from tenants.models import Tenant


def ip_annoncee(node_addr: str) -> str:
    """IP d'une adresse annoncée (`ip:port`), ou chaîne vide si inexploitable."""
    for candidat in (node_addr, node_addr.rpartition(':')[0].strip('[]')):
        try:
            return str(ipaddress.ip_address(candidat))
        except ValueError:
            continue
    return ''


class Device(models.Model):
    id = models.UUIDField(primary_key=True, default=uuid.uuid4, editable=False)
    tenant = models.ForeignKey(Tenant, on_delete=models.CASCADE, related_name='devices')
    installation_id = models.UUIDField(unique=True)
    mac_address = models.CharField(max_length=17, blank=True)
    hostname = models.CharField(max_length=200, blank=True)
    os = models.CharField(max_length=50, blank=True)
    node_addr = models.CharField(max_length=255, blank=True, help_text="IP:port annoncée par le nœud (ex: 192.168.200.130:9001)")
    web_addr = models.CharField(max_length=255, blank=True, help_text="IP:port de l'interface web PME (ex: 192.168.200.130:3000)")
    node_role = models.CharField(
        max_length=10, blank=True,
        choices=[('primary', 'Primaire'), ('standby', 'Standby')],
        help_text='Rôle PostgreSQL de ce nœud dans le cluster PME',
    )
    # ADR-005 : un témoin ne porte qu'un membre etcd (ni PostgreSQL ni nœud
    # AMANE) ; il assure la majorité etcd d'un cluster à deux serveurs et ne
    # consomme pas de poste de la licence.
    node_kind = models.CharField(
        max_length=10, default='serveur',
        choices=[('serveur', 'Serveur'), ('temoin', 'Témoin etcd')],
        help_text='Type de machine du cluster PME',
    )
    # Étape 2d : état du cluster vu par le nœud (garde de quorum en lecture,
    # `ss_consensus::evaluer_quorum`), remonté à chaque battement de cœur.
    etat_quorum = models.CharField(
        max_length=15, blank=True,
        choices=[('sain', 'Sain'), ('sous_le_seuil', 'Sous le seuil'), ('perdu', 'Quorum perdu')],
        help_text='État du cluster vu par ce nœud',
    )
    # Étape 3 : état de l'application hébergée sondé par le nœud (ok / ko).
    etat_application = models.CharField(
        max_length=2, blank=True,
        choices=[('ok', 'Disponible'), ('ko', 'Indisponible')],
        help_text="État de l'application hébergée vu par ce nœud",
    )
    # Étape 4 (ADR-008) : chiffrement du disque constaté par l'installeur.
    chiffrement_disque = models.CharField(
        max_length=8, blank=True,
        choices=[('oui', 'Chiffré'), ('non', 'Non chiffré'), ('inconnu', 'Inconnu')],
        help_text='Chiffrement du disque de la machine (BitLocker / LUKS)',
    )
    # Étape 8 (ADR-010) : récupération de la DEK après perte totale, état
    # partagé par le cluster (base `amane`) et remonté par chaque serveur.
    recuperation = models.CharField(
        max_length=16, blank=True,
        choices=[
            ('configuree', 'Configurée'),
            ('reportee', 'Reportée'),
            ('non_configuree', 'Non configurée'),
            ('dek_differente', 'DEK différente de celle du relais'),
        ],
        help_text='Récupération de la DEK : configurée, reportée, absente, ou cluster réinstallé à récupérer',
    )
    # S3d (ADR-014) : HTTPS de ce serveur, pour proposer le bon lien à la PME.
    # Ni l'autorité ni son empreinte ne passent par le portail : l'éditeur ne
    # doit pas pouvoir en faire accepter une autre aux postes.
    etat_https = models.CharField(
        max_length=10, blank=True,
        choices=[
            ('transition', 'HTTP et HTTPS'),
            ('seul', 'HTTPS seul'),
            ('a_enroler', 'Serveur à enrôler'),
            ('erreur', 'Certificat indisponible'),
        ],
        help_text='HTTPS de ce serveur, annoncé par le nœud',
    )
    console_port = models.PositiveIntegerField(
        null=True, blank=True, help_text="Port de la console d'administration du nœud",
    )
    last_failover_at = models.DateTimeField(
        null=True, blank=True,
        help_text='Dernier failover automatique détecté sur ce nœud',
    )
    failover_count = models.IntegerField(default=0)
    registered_at = models.DateTimeField(auto_now_add=True)
    last_seen = models.DateTimeField(auto_now=True)
    is_active = models.BooleanField(default=True)

    class Meta:
        ordering = ['-registered_at']

    def __str__(self) -> str:
        return f"{self.hostname or self.installation_id} ({self.tenant.name})"

    @property
    def is_within_license(self) -> bool:
        active_license = (
            self.tenant.licenses
            .filter(is_active=True)
            .order_by('-created_at')
            .first()
        )
        if active_license is None:
            return False
        active_device_count = (
            self.tenant.devices
            .filter(is_active=True)
            .exclude(node_kind='temoin')
            .count()
        )
        return active_device_count <= active_license.seats


class ReservationAmorcage(models.Model):
    """Machine autorisée à s'installer et pas encore annoncée (ADR-012).

    Elle est identifiée par son IP LAN, comme dans etcd. La ligne disparaît à
    la première annonce de la machine (`device_register`). Supprimer à la main
    celle du premier serveur permet d'en désigner un autre : seulement après
    s'être assuré que cette machine n'a pas créé de cluster.
    """
    tenant = models.ForeignKey(Tenant, on_delete=models.CASCADE, related_name='reservations_amorcage')
    adresse = models.GenericIPAddressField()
    hostname = models.CharField(max_length=200, blank=True)
    node_kind = models.CharField(max_length=10, default='serveur')
    premier_serveur = models.BooleanField(default=False, help_text='Génère la DEK du cluster')
    creee_le = models.DateTimeField(auto_now_add=True)
    vue_le = models.DateTimeField(auto_now=True)

    class Meta:
        verbose_name = "réservation d'amorçage"
        verbose_name_plural = "réservations d'amorçage"
        constraints = [
            models.UniqueConstraint(fields=['tenant', 'adresse'], name='amorcage_une_par_machine'),
            # Garde-fou en base, en plus du verrou sur le tenant.
            models.UniqueConstraint(fields=['tenant'], condition=models.Q(premier_serveur=True),
                                    name='amorcage_un_seul_premier'),
        ]

    def __str__(self) -> str:
        return f"{self.hostname or self.adresse} ({self.tenant.name})"


class AnnonceMaillage(models.Model):
    """Annonce d'une machine dans le maillage WireGuard de son cluster (F2b) :
    texte opaque pour l'éditeur, scellé par le code de cluster de la PME
    (`devices/api_maillage.py`). L'ordre des identifiants fait foi."""
    tenant = models.ForeignKey(Tenant, on_delete=models.CASCADE, related_name='annonces_maillage')
    cle = models.CharField(max_length=44, help_text='Clé publique WireGuard de la machine')
    annonce = models.TextField()
    publiee_le = models.DateTimeField(auto_now_add=True)

    class Meta:
        ordering = ['id']
        constraints = [
            models.UniqueConstraint(fields=['tenant', 'cle'], name='annonce_maillage_unique_par_machine'),
        ]

    def __str__(self) -> str:
        return f'{self.cle[:8]}… ({self.tenant.name})'
