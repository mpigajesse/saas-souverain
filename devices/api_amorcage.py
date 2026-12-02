"""Amorçage d'une machine PME : fonder le cluster, ou le rejoindre (ADR-012)."""
import ipaddress
import logging
import uuid
from datetime import timedelta

from django.db import transaction
from django.db.models import Q
from django.utils import timezone
from rest_framework import status
from rest_framework.decorators import api_view, permission_classes, throttle_classes
from rest_framework.permissions import AllowAny
from rest_framework.response import Response

from api.limites import LimiteJetonPme
from tenants.jeton import jeton_enregistrement
from tenants.models import Tenant

from .api_register import licence_en_cours, refus_sieges
from .models import ReservationAmorcage, ip_annoncee

logger = logging.getLogger(__name__)

# Une machine autorisée garde son siège le temps de s'installer (images à
# télécharger, PostgreSQL à copier) avant sa première annonce.
DUREE_RESERVATION = timedelta(hours=1)


def _erreur(message: str) -> Response:
    return Response({'status': 'error', 'message': message}, status=status.HTTP_400_BAD_REQUEST)


@api_view(['POST'])
@permission_classes([AllowAny])
@throttle_classes([LimiteJetonPme])
@transaction.atomic
def amorcage(request):
    """
    POST /api/devices/amorcage/   (en-tête Authorization: Bearer <REGISTRATION_TOKEN>)

    Appelé par `orchestrator init` avant le premier démarrage d'etcd. Corps :
      - adresse (IP)               : IP LAN de la machine, son identité dans etcd
      - hostname (str, optionnel)
      - node_kind (str, optionnel) : « serveur » (défaut) ou « temoin »

    Réponse 200 :
      - action « fonder »    : créer le cluster etcd
      - action « rejoindre » : rejoindre le cluster par l'une des IP de `pairs`
      - action « attendre »  : aucun serveur joignable connu ; redemander plus tard
      - premier_serveur      : cette machine génère la DEK du cluster

    Le portail désigne UN SEUL premier serveur par tenant. La ligne du tenant
    est verrouillée : des installations simultanées sont traitées l'une après
    l'autre et ne peuvent pas fonder chacune leur cluster. La désignation
    n'expire pas : un fondateur lent qui créerait son cluster après son
    remplacement en ferait deux. Elle prend fin quand la machine s'annonce
    (`device_register`), ou par suppression humaine dans `/admin/`.

    Refus (403) : mêmes motifs que `POST /api/devices/register/`. Une machine
    hors licence n'entre pas dans le cluster.
    """
    try:
        jeton = uuid.UUID(jeton_enregistrement(request))
    except ValueError:
        return _erreur('Jeton manquant ou invalide (en-tête Authorization: Bearer).')
    try:
        adresse = str(ipaddress.ip_address(str(request.data.get('adresse', ''))))
    except ValueError:
        return _erreur('adresse invalide (IP attendue).')
    genre = request.data.get('node_kind') or 'serveur'
    if genre not in ('serveur', 'temoin'):
        return _erreur('node_kind invalide (attendu : serveur ou temoin).')

    try:
        tenant = Tenant.objects.select_for_update().par_jeton(jeton).get()
    except Tenant.DoesNotExist:
        return Response(
            {'status': 'refused', 'reason': 'invalid_token', 'message': 'Token invalide ou tenant inactif.'},
            status=status.HTTP_403_FORBIDDEN,
        )
    licence, refus = licence_en_cours(tenant)
    if refus is not None:
        return refus

    machines = list(tenant.devices.filter(is_active=True))
    serveurs = [m for m in machines if m.node_kind != 'temoin']
    ip_serveurs = {ip_annoncee(m.node_addr) for m in serveurs}
    autres_reservations = tenant.reservations_amorcage.exclude(adresse=adresse)

    # Sièges : serveurs annoncés, plus ceux autorisés et pas encore annoncés.
    # Un témoin n'en consomme pas (ADR-005) ; une machine réinstallée à la même
    # adresse garde le sien.
    if genre == 'serveur' and adresse not in ip_serveurs:
        en_cours = autres_reservations.filter(node_kind='serveur').filter(
            Q(premier_serveur=True) | Q(vue_le__gte=timezone.now() - DUREE_RESERVATION),
        ).exclude(adresse__in=[ip for ip in ip_serveurs if ip])
        occupes = len(serveurs) + en_cours.count()
        if occupes >= licence.seats:
            logger.warning("Amorçage refusé : %s, licence complète (tenant %s)", adresse, tenant.id)
            return refus_sieges(occupes, licence.seats)

    designe = autres_reservations.filter(premier_serveur=True).first()
    autre_serveur = any(ip_annoncee(m.node_addr) != adresse for m in serveurs)
    premier = genre == 'serveur' and designe is None and not autre_serveur

    pairs = {ip_annoncee(m.node_addr) for m in machines}
    if designe is not None:
        pairs.add(designe.adresse)
    pairs -= {'', adresse}

    if pairs:
        action = 'rejoindre'
    elif premier:
        action = 'fonder'
    else:
        # Témoin avant tout serveur, ou serveur connu sans adresse exploitable :
        # fonder ici pourrait créer un second cluster.
        action = 'attendre'

    ReservationAmorcage.objects.update_or_create(
        tenant=tenant, adresse=adresse,
        defaults={
            'hostname': str(request.data.get('hostname', ''))[:200],
            'node_kind': genre,
            'premier_serveur': premier,
        },
    )
    logger.info("Amorçage : %s (%s) → %s, premier serveur : %s (tenant %s)",
                adresse, genre, action, premier, tenant.id)
    return Response({'action': action, 'pairs': sorted(pairs), 'premier_serveur': premier})
