"""Pile PME V3 générée par le portail — refonte V3, ADR-001, ADR-004, ADR-005.

Ces tests verrouillent les promesses de ce que le portail sert à une PME :

- images épinglées par digest, et refus de générer la pile sans elles ;
- aucun secret connu du portail (plus de mot de passe dérivé du jeton) ;
- bascule du nœud Rust neutralisée : etcd + Patroni décident seuls ;
- deux types de machine, serveur et témoin, servis par une définition unique ;
- installeurs Windows et Linux qui déroulent les mêmes étapes, sans question
  sur le primaire.
"""
import base64
import json
import re
import tempfile
import uuid
from datetime import date
from pathlib import Path

import yaml
from django.contrib.auth.models import User
from django.core.exceptions import ValidationError
from django.test import TestCase, override_settings
from rest_framework import status

from devices.models import Device
from licenses.models import License
from tenants.models import Tenant
from tenants.pile import IMAGES_PILE

HOTE = '192.168.7.7'
DIGEST = 'sha256:' + 'ab' * 32
MANIFESTE = {
    'publie_le': '2026-10-29T00:00:00',
    'images': {nom: f'amane/{nom}@{DIGEST}' for nom in IMAGES_PILE},
}
# Orchestrateur publié avec les options du moindre privilège (F1b, F3b, F4b) et
# du maillage (F2b) ; MANIFESTE décrit une publication antérieure.
MANIFESTE_2 = {**MANIFESTE, 'niveau': 2}
REGLAGES = dict(ALLOWED_HOSTS=[HOTE], REGISTRY_PORT='5000')


def ecrire_manifeste(media_root: str, contenu) -> None:
    dossier = Path(media_root) / 'node-images'
    dossier.mkdir(parents=True, exist_ok=True)
    texte = contenu if isinstance(contenu, str) else json.dumps(contenu)
    (dossier / 'pile.json').write_text(texte, encoding='utf-8')


def corps(response) -> str:
    if response.streaming:
        return b''.join(response.streaming_content).decode('utf-8')
    return response.content.decode('utf-8')


class BasePile(TestCase):
    """Tenant PME connecté + manifeste d'images publié dans un MEDIA_ROOT
    temporaire."""

    @classmethod
    def setUpTestData(cls):
        cls.user = User.objects.create_user(username='pme-v3', password='x')
        cls.tenant = Tenant.objects.create(
            name='Boulangerie Martin', email='v3@boulangerie-martin.fr',
            employee_count=5, user=cls.user,
        )
        License.objects.create(tenant=cls.tenant, plan='starter', seats=2, starts_at=date.today())

    def setUp(self):
        self.media = tempfile.TemporaryDirectory()
        self.addCleanup(self.media.cleanup)
        ecrire_manifeste(self.media.name, MANIFESTE)
        reglages = override_settings(MEDIA_ROOT=self.media.name, **REGLAGES)
        reglages.enable()
        self.addCleanup(reglages.disable)
        self.client.force_login(self.user)

    def compose(self, type_machine='serveur', par_jeton=False):
        if par_jeton:
            r = self.client.get('/api/tenants/pme/compose/', {
                'token': str(self.tenant.registration_token), 'type': type_machine,
            }, HTTP_HOST=HOTE)
        else:
            r = self.client.get('/api/tenants/me/download/compose/', {'type': type_machine}, HTTP_HOST=HOTE)
        return r

    def installeur(self, os_type, type_machine='serveur'):
        return self.client.get(
            f'/api/tenants/me/download/installer/{os_type}/', {'type': type_machine}, HTTP_HOST=HOTE,
        )


class DesignationPremierServeurTests(BasePile):
    """ADR-012 : la désignation du portail l'emporte sur le NODE_MODE du `.env`."""

    def test_le_noeud_charge_la_designation_avant_de_choisir_son_mode(self):
        service = yaml.safe_load(corps(self.compose()))['services']['ss-node']
        commande = ' '.join(service['entrypoint'])
        self.assertIn('. /amane/secrets/noeud.env', commande)
        self.assertLess(commande.index('noeud.env'), commande.index('--mode'))
        # Fichier absent (ancien portail, machine déjà installée) : sans effet.
        self.assertIn('if [ -f /amane/secrets/noeud.env ]', commande)


class ImagesEpingleesTests(BasePile):
    """ADR-005, décision 3 : la PME exécute exactement ce qui a été validé."""

    def test_toutes_les_images_sont_epinglees_par_digest(self):
        for type_machine in ('serveur', 'temoin'):
            texte = corps(self.compose(type_machine))
            images = re.findall(r'^\s+image:\s*(\S+)', texte, re.M)
            self.assertTrue(images, type_machine)
            for image in images:
                self.assertRegex(image, rf'^{HOTE}:5000/amane/[a-z]+@{DIGEST}$', type_machine)

    def test_sans_manifeste_la_pile_nest_pas_generee(self):
        (Path(self.media.name) / 'node-images' / 'pile.json').unlink()
        self.assertEqual(self.compose().status_code, status.HTTP_503_SERVICE_UNAVAILABLE)
        self.assertEqual(self.compose(par_jeton=True).status_code, status.HTTP_503_SERVICE_UNAVAILABLE)

    def test_une_image_referencee_par_tag_est_refusee(self):
        manifeste = json.loads(json.dumps(MANIFESTE))
        manifeste['images']['postgresql'] = 'amane/spilo-17:4.0-p3'
        ecrire_manifeste(self.media.name, manifeste)
        self.assertEqual(self.compose().status_code, status.HTTP_503_SERVICE_UNAVAILABLE)

    def test_manifeste_illisible(self):
        ecrire_manifeste(self.media.name, '{pas du json')
        self.assertEqual(self.compose().status_code, status.HTTP_503_SERVICE_UNAVAILABLE)


class ComposeServeurTests(BasePile):

    def setUp(self):
        super().setUp()
        r = self.compose()
        self.assertEqual(r.status_code, status.HTTP_200_OK)
        self.texte = corps(r)
        self.doc = yaml.safe_load(self.texte)

    def test_services_de_la_pile(self):
        self.assertEqual(sorted(self.doc['services']), [
            'amane-etcd', 'amane-haproxy', 'amane-init', 'amane-orchestrateur',
            'amane-postgresql', 'pgadmin', 'ss-node',
        ])
        self.assertNotIn('watchtower', self.texte)

    def test_aucun_secret_connu_du_portail(self):
        """ADR-005, décision 4 : plus aucun mot de passe dérivé du jeton."""
        for interdit in (r'sha256sum', r'PG_PASSWORD', r'REPLICATION_PASSWORD', r'PGADMIN_PASSWORD:'):
            self.assertNotRegex(self.texte, interdit)
        self.assertNotIn(str(self.tenant.registration_token), self.texte)
        # Les conteneurs lisent les secrets générés sur le réseau de la PME.
        for service in ('amane-postgresql', 'ss-node', 'pgadmin'):
            self.assertIn('/amane/secrets/postgresql.env', json.dumps(self.doc['services'][service]))

    def test_le_noeud_lit_patroni_et_ecrit_par_haproxy(self):
        """Étape 2c : le nœud ne décide d'aucune bascule, il lit son rôle dans
        Patroni et écrit sur le primaire du moment par HAProxy."""
        env = self.doc['services']['ss-node']['environment']
        self.assertEqual(env['PATRONI_URL'], 'http://amane-postgresql:8008')
        self.assertNotIn('CLUSTER_PEERS', env)
        self.assertIn('amane:$${AMANE_PG_PASSWORD}@amane-haproxy:5000/amane', self.texte)

    def test_patroni_annonce_lip_lan_et_replique_en_synchrone(self):
        env = self.doc['services']['amane-postgresql']['environment']
        self.assertEqual(env['PG_CONNECT_ADDRESS'], '${NODE_IP}:5432')
        self.assertEqual(env['RESTAPI_CONNECT_ADDRESS'], '${NODE_IP}:8008')
        dcs = yaml.safe_load(env['SPILO_CONFIGURATION'])['bootstrap']['dcs']
        self.assertTrue(dcs['synchronous_mode'])
        self.assertEqual(dcs['postgresql']['parameters']['max_wal_senders'], 5)
        self.assertNotIn('synchronous_mode_stop_on_limit', self.texte)

    def test_membre_patroni_nomme_comme_la_machine(self):
        """Spilo nomme le membre d'après le nom d'hôte du conteneur : sans ce
        nom, l'orchestrateur ne reconnaîtrait pas son nœud local (constaté à
        l'essai sur trois machines de l'étape 2b)."""
        pg = self.doc['services']['amane-postgresql']
        self.assertEqual(pg['hostname'], '${NODE_HOSTNAME}')
        orch = self.doc['services']['amane-orchestrateur']
        self.assertEqual(orch['environment']['AMANE_NODE_ID'], '${NODE_HOSTNAME}')

    def test_orchestrateur_decouvre_et_gere_haproxy(self):
        cmd = self.doc['services']['amane-orchestrateur']['command']
        for option in ('-supervisor', '-decouvrir', '-secrets=/amane/secrets/postgresql.env', '-haproxy-dossier=/amane/haproxy'):
            self.assertIn(option, cmd)
        init = self.doc['services']['amane-init']['command']
        self.assertEqual(init[0], 'init')
        self.assertIn('-portail=${SAAS_URL}', init)

    def test_etcd_et_postgresql_joignables_par_les_autres_machines(self):
        # Par l'IP de la machine seulement (F2), pas sur toutes ses interfaces.
        ip = '${NODE_IP:?NODE_IP absent du .env}'
        self.assertEqual(self.doc['services']['amane-etcd']['ports'], [f'{ip}:2379:2379', f'{ip}:2380:2380'])
        self.assertEqual(self.doc['services']['amane-postgresql']['ports'], [f'{ip}:5432:5432', f'{ip}:8008:8008'])
        self.assertNotIn('ports', self.doc['services']['amane-haproxy'])

    def test_voie_par_jeton_identique_a_la_voie_par_session(self):
        def nettoyer(texte):
            return [l for l in texte.splitlines() if not l.startswith('# Générée le')]
        self.assertEqual(nettoyer(corps(self.compose(par_jeton=True))), nettoyer(self.texte))


class ComposeTemoinTests(BasePile):

    def test_le_temoin_ne_porte_quun_membre_etcd(self):
        r = self.compose('temoin')
        self.assertEqual(r.status_code, status.HTTP_200_OK)
        doc = yaml.safe_load(corps(r))
        self.assertEqual(sorted(doc['services']), ['amane-etcd', 'amane-init', 'amane-temoin'])
        self.assertEqual(doc['services']['amane-temoin']['command'][0], 'temoin')
        self.assertNotIn('postgresql', corps(r))

    def test_type_invalide(self):
        self.assertEqual(self.compose('arbitre').status_code, status.HTTP_400_BAD_REQUEST)
        self.assertEqual(self.compose('arbitre', par_jeton=True).status_code, status.HTTP_400_BAD_REQUEST)
        self.assertEqual(self.installeur('linux', 'arbitre').status_code, status.HTTP_400_BAD_REQUEST)


class InstalleursTests(BasePile):
    """Windows et Linux déroulent les mêmes étapes (V3)."""

    CLES_ENV = ('NODE_IP', 'NODE_HOSTNAME', 'NODE_MODE', 'WEB_PORT', 'CONSOLE_PORT', 'SAAS_URL',
                'RELAY_URL', 'REGISTRATION_TOKEN', 'TENANT_ID', 'PGADMIN_EMAIL')

    def textes(self, type_machine='serveur'):
        out = {}
        for os_type in ('linux', 'windows'):
            r = self.installeur(os_type, type_machine)
            self.assertEqual(r.status_code, status.HTTP_200_OK)
            out[os_type] = (corps(r), r['Content-Disposition'])
        return out

    def test_meme_env_des_deux_cotes(self):
        for os_type, (texte, _) in self.textes().items():
            for cle in self.CLES_ENV:
                self.assertRegex(texte, rf'(?m)^(echo )?{cle}=', f'{os_type} : {cle}')

    def test_plus_aucune_question_ni_derivation(self):
        for type_machine in ('serveur', 'temoin'):
            for os_type, (texte, _) in self.textes(type_machine).items():
                for interdit in ('PRIMARY_IP', 'sha256sum', 'SHA256', 'docker load', 'read -rp', 'set /p'):
                    self.assertNotIn(interdit, texte, f'{os_type}/{type_machine} : {interdit}')

    def test_pile_telechargee_avec_le_type_de_machine(self):
        for type_machine in ('serveur', 'temoin'):
            for os_type, (texte, disposition) in self.textes(type_machine).items():
                self.assertIn('/api/tenants/pme/compose/?type=', texte)
                self.assertIn('docker compose pull', texte)
                self.assertIn(f'TYPE_MACHINE={type_machine}', texte.replace('"', '').replace('set ', ''))
                if type_machine == 'temoin':
                    self.assertIn('-temoin.', disposition, os_type)

    def test_pare_feu(self):
        serveur = self.textes('serveur')
        self.assertIn('2379/tcp 2380/tcp 5432/tcp 8008/tcp', serveur['linux'][0])
        self.assertIn('-LocalPort 2379,2380', serveur['windows'][0])
        self.assertIn('-LocalPort 5432,8008', serveur['windows'][0])

    def test_console_sur_son_propre_port(self):
        """APP-01 : publié, transmis au nœud et ouvert au pare-feu, serveur seulement."""
        noeud = yaml.safe_load(corps(self.compose()))['services']['ss-node']
        self.assertEqual(noeud['environment']['CONSOLE_PORT'], '${CONSOLE_PORT:-9002}')
        self.assertIn('${CONSOLE_PORT:-9002}:${CONSOLE_PORT:-9002}', noeud['ports'])
        for maillage in (False, True):
            Tenant.objects.filter(pk=self.tenant.pk).update(maillage=maillage)
            self.tenant.refresh_from_db()
            textes = self.textes('serveur')
            ports = [l for l in textes['linux'][0].splitlines() if 'PORTS=' in l and '${WEB_PORT}/tcp' in l]
            self.assertTrue(ports)
            for ligne in ports:
                self.assertIn('${WEB_PORT}/tcp ${CONSOLE_PORT}/tcp', ligne)
            self.assertIn('-LocalPort !WEB_PORT!,!CONSOLE_PORT! -RemoteAddress LocalSubnet', textes['windows'][0])
            for texte, _ in textes.values():
                self.assertIn('/amane/certificat', texte)

    def test_ancienne_pile_arretee_sans_perdre_ses_volumes(self):
        for os_type, (texte, _) in self.textes().items():
            self.assertIn('ElBaraaConsult' if os_type == 'windows' else '/opt/elbaraa-pme', texte)
            self.assertNotIn('down -v', texte, os_type)

    def test_premier_serveur_detecte_par_cluster_status(self):
        for os_type, (texte, _) in self.textes().items():
            self.assertIn('/api/devices/cluster-status/', texte, os_type)
            self.assertIn('node_kind', texte, os_type)

    def test_registre_non_securise_et_demarrage_au_boot(self):
        textes = self.textes()
        self.assertIn('insecure-registries', textes['linux'][0])
        self.assertIn('insecure-registries', textes['windows'][0])
        self.assertIn('systemctl enable amane-pme.service', textes['linux'][0])
        self.assertIn('schtasks /create /tn "AmanePME"', textes['windows'][0])

    def test_installeur_windows_en_ascii_pur(self):
        for type_machine in ('serveur', 'temoin'):
            texte = self.textes(type_machine)['windows'][0]
            self.assertEqual(texte, texte.encode('ascii', 'ignore').decode('ascii'), type_machine)

    def test_adresse_de_la_route_vers_le_portail(self):
        # Sur Tailscale (100.x), aucun préfixe /24 commun avec le portail : l'adresse
        # annoncée à etcd et Patroni est la source de la route vers le portail.
        for type_machine in ('serveur', 'temoin'):
            textes = self.textes(type_machine)
            self.assertIn('ip -4 route get "$SAAS_IP"', textes['linux'][0], type_machine)
            self.assertRegex(textes['windows'][0], r"GetHostAddresses\('[0-9.]+'\)", type_machine)
            self.assertIn('Find-NetRoute -RemoteIPAddress', textes['windows'][0], type_machine)


class EspacePmeTests(BasePile):

    def ajouter(self, kind, n):
        for i in range(n):
            Device.objects.create(
                tenant=self.tenant, installation_id=f'00000000-0000-4000-8000-{kind[:1]}{i:011d}'.replace('s', '1').replace('t', '2'),
                hostname=f'{kind}-{i}', node_kind=kind, node_addr=f'192.168.1.{10 + i}:9001',
            )

    def moi(self):
        return self.client.get('/api/tenants/me/', HTTP_HOST=HOTE).json()

    def test_mot_de_passe_pgadmin_inconnu_du_portail(self):
        donnees = self.moi()
        self.assertNotIn('password', donnees['pgadmin'])
        self.assertTrue(donnees['pgadmin']['email'].startswith('admin@pme'))

    def test_temoin_conseille_a_deux_serveurs(self):
        self.ajouter('serveur', 2)
        self.assertTrue(self.moi()['besoin_temoin'])
        self.ajouter('temoin', 1)
        self.assertFalse(self.moi()['besoin_temoin'])

    def test_temoin_inutile_a_trois_serveurs(self):
        self.ajouter('serveur', 3)
        self.assertFalse(self.moi()['besoin_temoin'])

    def test_liens_dinstallation_du_temoin(self):
        liens = self.client.get('/api/tenants/me/onboarding/', HTTP_HOST=HOTE).json()['downloads']
        self.assertTrue(liens['installer_temoin_linux'].endswith('?type=temoin'))
        self.assertTrue(liens['installer_temoin_windows'].endswith('?type=temoin'))


class EnregistrementTemoinTests(TestCase):
    """Un témoin s'enregistre comme une machine mais ne consomme pas de poste."""

    URL = '/api/devices/register/'

    @classmethod
    def setUpTestData(cls):
        cls.tenant = Tenant.objects.create(name='PME', email='temoin@pme.fr', employee_count=1)
        License.objects.create(tenant=cls.tenant, plan='starter', seats=1, starts_at=date.today())

    def enregistrer(self, installation_id, kind=None):
        corps_json = {'tenant_token': str(self.tenant.registration_token), 'installation_id': installation_id,
                      'node_addr': '192.168.1.30:2379'}
        if kind:
            corps_json['node_kind'] = kind
        return self.client.post(self.URL, corps_json, content_type='application/json')

    def test_le_temoin_ne_consomme_pas_de_poste(self):
        self.assertEqual(self.enregistrer('11111111-1111-4111-8111-111111111111').status_code, 201)
        r = self.enregistrer('22222222-2222-4222-8222-222222222222', 'temoin')
        self.assertEqual(r.status_code, 201, r.content)
        self.assertTrue(self.tenant.licence_status['ok'])
        self.assertEqual(self.tenant.licence_status['used'], 1)
        # Un second SERVEUR dépasse bien la licence.
        self.assertEqual(self.enregistrer('33333333-3333-4333-8333-333333333333').status_code, 403)

    def test_type_invalide_refuse(self):
        self.assertEqual(self.enregistrer('44444444-4444-4444-8444-444444444444', 'arbitre').status_code, 400)

    def test_cluster_status_expose_le_type(self):
        self.enregistrer('55555555-5555-4555-8555-555555555555', 'temoin')
        noeuds = self.client.get('/api/devices/cluster-status/', {'token': str(self.tenant.registration_token)}).json()
        self.assertEqual(noeuds['active_nodes'][0]['node_kind'], 'temoin')


class EtatClusterTests(TestCase):
    """Étape 2d : l'état du cluster remonté par les nœuds alerte la PME et
    l'éditeur quand les écritures ne sont plus protégées."""

    @classmethod
    def setUpTestData(cls):
        cls.staff = User.objects.create_user(username='editeur-2d', password='x', is_staff=True)
        cls.tenant = Tenant.objects.create(name='PME 2d', email='etat@pme.fr', employee_count=3)
        License.objects.create(tenant=cls.tenant, plan='starter', seats=3, starts_at=date.today())

    def annoncer(self, installation_id, etat, role='primary'):
        return self.client.post('/api/devices/register/', {
            'tenant_token': str(self.tenant.registration_token), 'installation_id': installation_id,
            'node_addr': '192.168.1.10:9001', 'node_role': role, 'etat_quorum': etat,
        }, content_type='application/json')

    def test_etat_enregistre_et_valide(self):
        self.assertEqual(self.annoncer('aaaaaaaa-0000-4000-8000-000000000001', 'sain').status_code, 201)
        self.assertEqual(Device.objects.get(hostname='').etat_quorum, 'sain')
        self.assertEqual(self.annoncer('aaaaaaaa-0000-4000-8000-000000000002', 'inconnu').status_code, 400)
        # Un battement de cœur sans état ne l'efface pas.
        self.annoncer('aaaaaaaa-0000-4000-8000-000000000001', '')
        self.assertEqual(Device.objects.get(installation_id='aaaaaaaa-0000-4000-8000-000000000001').etat_quorum, 'sain')

    def test_le_tenant_prend_le_pire_etat_de_ses_serveurs(self):
        self.assertIsNone(self.tenant.etat_cluster)
        self.annoncer('bbbbbbbb-0000-4000-8000-000000000001', 'sain')
        self.assertEqual(self.tenant.etat_cluster, 'sain')
        self.annoncer('bbbbbbbb-0000-4000-8000-000000000002', 'sous_le_seuil', 'standby')
        self.assertEqual(self.tenant.etat_cluster, 'sous_le_seuil')

    def test_alerte_dans_la_supervision_editeur(self):
        self.annoncer('cccccccc-0000-4000-8000-000000000001', 'sous_le_seuil')
        self.client.force_login(self.staff)
        clusters = self.client.get('/api/clusters/').json()['clusters']
        entree = next(c for c in clusters if c['tenant']['name'] == 'PME 2d')
        self.assertEqual(entree['etat_cluster'], 'sous_le_seuil')
        self.assertEqual(entree['health'], 'unprotected')
        self.assertTrue(entree['is_alert'])


# ── Étape 3 : application externe hébergée ──────────────────────────────────

from unittest import mock  # noqa: E402

from tenants.manifeste import ManifesteInvalide, pour_compose, valider  # noqa: E402

MANIFESTE_APP = {
    'type_artefact': 'docker',
    'image': 'editeurs/facturation@' + DIGEST,
    'commande': ['/app/serveur', '--port', '8080'],
    'port': 8080,
    'sante': '/sante',
    'variables': {'APP_ENV': 'production', 'DEVISE': '$EUR'},
    'base_de_donnees': {'variables': {
        'DATABASE_URL': 'postgres://{utilisateur}:{mot_de_passe}@{hote}:{port}/{base}',
    }},
    'volumes': [{'nom': 'fichiers', 'chemin': '/data'}],
}


class ManifesteTests(TestCase):

    def test_manifeste_complet_accepte(self):
        m = valider(MANIFESTE_APP)
        self.assertEqual(m['port'], 8080)
        self.assertEqual(m['base_de_donnees']['variables']['DATABASE_URL'], MANIFESTE_APP['base_de_donnees']['variables']['DATABASE_URL'])

    def test_refus(self):
        def avec(**modif):
            m = json.loads(json.dumps(MANIFESTE_APP))
            m.update(modif)
            return m
        cas = {
            'binaire pas encore pris en charge': avec(type_artefact='binaire'),
            'type inconnu': avec(type_artefact='vm'),
            'image par tag': avec(image='editeurs/facturation:1.0'),
            'commande vide': avec(commande=[]),
            'port hors bornes': avec(port=70000),
            'port booléen': avec(port=True),
            'santé relative': avec(sante='sante'),
            'variable réservée AMANE_': avec(variables={'AMANE_X': '1'}),
            'espace réservé inconnu': avec(base_de_donnees={'variables': {'URL': '{jeton}'}}),
            'base sans variable': avec(base_de_donnees={'variables': {}}),
            'volume à la racine': avec(volumes=[{'nom': 'x', 'chemin': '/'}]),
            'volume en double': avec(volumes=[{'nom': 'x', 'chemin': '/a'}, {'nom': 'x', 'chemin': '/b'}]),
            'variable sur plusieurs lignes': avec(variables={'X': 'a\nb'}),
        }
        for nom, manifeste in cas.items():
            with self.assertRaises(ManifesteInvalide, msg=nom):
                valider(manifeste)
        with self.assertRaises(ManifesteInvalide):
            valider('pas un objet')

    def test_noms_de_variables_minuscules_et_avec_sections_acceptes(self):
        # Listmonk lit la config par variables d'env en minuscules + séparateur
        # de section `__` (LISTMONK_app__address, LISTMONK_db__host) : le
        # validateur doit les accepter, tout en gardant AMANE_ réservé.
        m = json.loads(json.dumps(MANIFESTE_APP))
        m['variables'] = {
            'LISTMONK_app__address': '0.0.0.0:9000',
            'LISTMONK_db__ssl_mode': 'disable',
        }
        valide = valider(m)
        self.assertEqual(valide['variables']['LISTMONK_app__address'], '0.0.0.0:9000')
        self.assertEqual(valide['variables']['LISTMONK_db__ssl_mode'], 'disable')
        # AMANE_ reste réservé même avec des minuscules derrière le préfixe.
        reserve = {**json.loads(json.dumps(MANIFESTE_APP)), 'variables': {'AMANE_debug': '1'}}
        with self.assertRaises(ManifesteInvalide):
            valider(reserve)

    def test_manifeste_listmonk_reel_valide(self):
        # Le manifeste Listmonk réel (ha-lab/listmonk/manifeste.json) doit
        # passer valider() et produire un contexte compose avec pre_start.
        chemin = Path(__file__).resolve().parent.parent / 'ha-lab' / 'listmonk' / 'manifeste.json'
        if not chemin.exists():
            self.skipTest('manifeste Listmonk non présent dans ce checkout')
        data = json.loads(chemin.read_text())
        valide = valider(data)
        ctx = pour_compose(data, 'localhost:5000')
        self.assertEqual(valide['port'], 9000)
        self.assertEqual(valide['sante'], '/health')
        self.assertEqual(len(valide['hooks']['pre_start']), 2)
        self.assertIsNotNone(ctx['pre_start'])
        self.assertIn('--install', ctx['pre_start'])
        self.assertIn('localhost:5000/listmonk/listmonk@sha256:', ctx['image'])

    def test_mise_en_forme_compose_echappe_les_dollars(self):
        ctx = pour_compose(MANIFESTE_APP, '192.168.7.7:5000')
        self.assertEqual(ctx['image'], '192.168.7.7:5000/editeurs/facturation@' + DIGEST)
        self.assertIn(('DEVISE', '"$$EUR"'), ctx['environnement'])
        self.assertTrue(any(nom == 'AMANE_MODELES' for nom, _ in ctx['environnement']))

    def test_manifeste_sans_hooks_accepte(self):
        self.assertEqual(valider(MANIFESTE_APP)['hooks'], {})

    def test_hooks_pre_start_accepte(self):
        m = json.loads(json.dumps(MANIFESTE_APP))
        m['hooks'] = {'pre_start': [
            ['/listmonk', '--install', '--idempotent', '--yes'],
            ['/listmonk', '--upgrade', '--yes'],
        ]}
        valide = valider(m)
        self.assertEqual(valide['hooks']['pre_start'], [
            ['/listmonk', '--install', '--idempotent', '--yes'],
            ['/listmonk', '--upgrade', '--yes'],
        ])

    def test_hooks_pre_start_refuse_cas_invalides(self):
        def avec_hook(pre):
            m = json.loads(json.dumps(MANIFESTE_APP))
            m['hooks'] = {'pre_start': pre}
            return m
        cas = {
            'chaîne seule': avec_hook('echo hi'),
            'liste vide': avec_hook([]),
            'commande vide': avec_hook([[]]),
            'retour ligne dans argv': avec_hook([['/x', 'a\nb']]),
            'commande non-liste': avec_hook([['/x'], 'echo']),
            'pre_start indisponible': avec_hook({'a': 1}),
        }
        hors_cas = {'clé inconnue': {'pre_start': [], 'post_stop': []}}
        for nom, manifeste in cas.items():
            with self.assertRaises(ManifesteInvalide, msg=nom):
                valider(manifeste)

    def test_hooks_cle_inconnue_refusee(self):
        m = json.loads(json.dumps(MANIFESTE_APP))
        m['hooks'] = {'post_stop': [['/cleanup.sh']]}
        with self.assertRaises(ManifesteInvalide):
            valider(m)

    def test_hooks_rendu_pre_start_dans_compose(self):
        m = json.loads(json.dumps(MANIFESTE_APP))
        m['hooks'] = {'pre_start': [
            ['/listmonk', '--install', '--yes'],
            ['/listmonk', '--upgrade', '--yes'],
        ]}
        ctx = pour_compose(m, '192.168.7.7:5000')
        self.assertIsNotNone(ctx['pre_start'])
        self.assertIn('listmonk', ctx['pre_start'])
        self.assertNotIn('\n', ctx['pre_start'])

    def test_hooks_absent_pas_de_pre_start_dans_compose(self):
        self.assertIsNone(pour_compose(MANIFESTE_APP, '192.168.7.7:5000')['pre_start'])


class PileAvecApplicationTests(BasePile):

    def setUp(self):
        super().setUp()
        patch = mock.patch('tenants.services.application_du_tenant', return_value=MANIFESTE_APP)
        patch.start()
        self.addCleanup(patch.stop)
        r = self.compose()
        self.assertEqual(r.status_code, status.HTTP_200_OK)
        self.texte = corps(r)
        self.doc = yaml.safe_load(self.texte)

    def test_l_application_est_privee_des_privileges_inutiles(self):
        # F4 : image tierce, non modifiable. Sans cap_drop: ALL (les images qui
        # démarrent en root puis changent d'utilisateur — gosu, su-exec —
        # s'arrêteraient), mais sans élévation possible ni socket brute.
        app = self.doc['services']['amane-application']
        self.assertEqual(app.get('security_opt'), ['no-new-privileges:true'])
        self.assertEqual(sorted(app.get('cap_drop', [])),
                         sorted(['NET_RAW', 'MKNOD', 'SYS_CHROOT', 'SETFCAP', 'SETPCAP', 'AUDIT_WRITE']))
        self.assertNotIn('cap_add', app)
        self.assertNotIn('privileged', app)

    def test_l_application_n_a_aucun_montage_de_l_hote(self):
        # Verrou de D-05 : les volumes du manifeste deviennent des volumes
        # NOMMÉS. Un chemin de l'hôte (bind mount, source absolue ou relative)
        # rendrait critique tout chemin accepté par le validateur.
        app = self.doc['services']['amane-application']
        declares = set(self.doc.get('volumes') or {})
        for montage in app['volumes']:
            source = montage.split(':', 1)[0]
            self.assertFalse(source.startswith(('/', '.', '~')), montage)
            self.assertIn(source, declares, montage)

    def test_service_de_l_application(self):
        app = self.doc['services']['amane-application']
        self.assertEqual(app['image'], f'{HOTE}:5000/editeurs/facturation@{DIGEST}')
        self.assertEqual(app['entrypoint'][:2], ['/amane/bin/orchestrator', 'lancer'])
        self.assertEqual(app['command'], ['/app/serveur', '--port', '8080'])
        self.assertEqual(app['environment']['DEVISE'], '$$EUR')
        modeles = json.loads(app['environment']['AMANE_MODELES'])
        self.assertIn('{mot_de_passe}', modeles['DATABASE_URL'])
        self.assertIn('app-fichiers:/data', app['volumes'])
        self.assertIn('app-fichiers', self.doc['volumes'])

    def test_aucun_secret_de_l_application_dans_la_pile(self):
        self.assertNotIn('AMANE_APP_DB_MOT_DE_PASSE', self.texte)
        self.assertIn('-application-secrets=/amane/secrets-application/application.env', self.doc['services']['amane-orchestrateur']['command'])
        self.assertIn('-copier-binaire=/amane/bin', self.doc['services']['amane-init']['command'])
        self.assertIn('-dossier-secrets-application=/amane/secrets-application', self.doc['services']['amane-init']['command'])

    def test_l_application_ne_voit_pas_les_secrets_du_cluster(self):
        # Le volume `secrets` porte le mot de passe du superutilisateur
        # PostgreSQL, joignable par HAProxy depuis le réseau de l'application :
        # elle ne monte que ses propres identifiants (faille du 2026-11-04).
        app = self.doc['services']['amane-application']
        self.assertNotIn('secrets:/amane/secrets:ro', app['volumes'])
        self.assertFalse([v for v in app['volumes'] if v.startswith('secrets:')], app['volumes'])
        self.assertIn('secrets-application:/amane/secrets-application:ro', app['volumes'])
        self.assertIn('-secrets=/amane/secrets-application/application.env', app['entrypoint'])
        self.assertIn('secrets-application', self.doc['volumes'])
        # Seuls l'amorçage et l'orchestrateur, qui l'écrit, y ont accès en écriture.
        for service, conf in self.doc['services'].items():
            montages = [v for v in conf.get('volumes', []) if v.startswith('secrets-application:')]
            if service in ('amane-init', 'amane-orchestrateur'):
                self.assertEqual(montages, ['secrets-application:/amane/secrets-application'], service)
            elif service == 'amane-application':
                self.assertEqual(montages, ['secrets-application:/amane/secrets-application:ro'])
            else:
                self.assertEqual(montages, [], service)

    def test_le_noeud_sert_l_application(self):
        env = self.doc['services']['ss-node']['environment']
        self.assertEqual(env['AMANE_APP_URL'], 'http://amane-application:8080')
        self.assertEqual(env['AMANE_APP_SANTE'], '/sante')
        # Sa base est sauvegardée avec celle du nœud, sans que le nœud lise ses identifiants.
        self.assertEqual(env['AMANE_APP_BASE'], 'application')
        self.assertFalse([v for v in self.doc['services']['ss-node']['volumes'] if v.startswith('secrets-application')])

    def test_le_temoin_n_heberge_jamais_l_application(self):
        self.assertNotIn('amane-application', corps(self.compose('temoin')))

    def test_application_sans_base(self):
        sans_base = {k: v for k, v in MANIFESTE_APP.items() if k not in ('base_de_donnees', 'volumes')}
        with mock.patch('tenants.services.application_du_tenant', return_value=sans_base):
            doc = yaml.safe_load(corps(self.compose()))
        app = doc['services']['amane-application']
        self.assertNotIn('entrypoint', app)
        self.assertNotIn('amane-bin', doc['volumes'])
        self.assertNotIn('-application-secrets=/amane/secrets-application/application.env', doc['services']['amane-orchestrateur']['command'])
        self.assertNotIn('secrets-application', doc['volumes'])
        self.assertNotIn('AMANE_APP_BASE', doc['services']['ss-node']['environment'])


# ── Étape 4 : confinement et chiffrement ────────────────────────────────────

class ConfinementTests(PileAvecApplicationTests):
    """L'application hébergée ne peut rien envoyer hors du cluster (ADR-003)."""

    def test_reseau_de_l_application_interne_sans_sortie(self):
        reseau = self.doc['networks']['amane-application']
        self.assertTrue(reseau['internal'])
        self.assertEqual(self.doc['services']['amane-application']['networks'], ['amane-application'])
        # Seuls le nœud (interface) et HAProxy (base) la rejoignent.
        for service in ('ss-node', 'amane-haproxy'):
            self.assertIn('amane-application', self.doc['services'][service]['networks'])
        for service in ('amane-etcd', 'amane-postgresql', 'amane-orchestrateur', 'pgadmin'):
            self.assertNotIn('amane-application', self.doc['services'][service]['networks'])

    def test_chiffrement_du_disque_transmis_au_noeud(self):
        env = self.doc['services']['ss-node']['environment']
        self.assertEqual(env['CHIFFREMENT_DISQUE'], '${CHIFFREMENT_DISQUE:-inconnu}')


class SansApplicationPasDeReseauInterneTests(BasePile):

    def test_pas_de_reseau_applicatif(self):
        doc = yaml.safe_load(corps(self.compose()))
        self.assertNotIn('amane-application', doc['networks'])
        self.assertEqual(doc['services']['ss-node']['networks'], ['amane'])


class ChiffrementDisqueTests(InstalleursTests):

    def test_les_installeurs_verifient_le_chiffrement_du_disque(self):
        textes = self.textes()
        self.assertIn('lsblk -s -no TYPE', textes['linux'][0])
        self.assertIn('Get-BitLockerVolume', textes['windows'][0])
        for os_type, (texte, _) in textes.items():
            self.assertRegex(texte, r'(?m)^(echo )?CHIFFREMENT_DISQUE=', os_type)

    def test_le_portail_enregistre_le_chiffrement(self):
        r = self.client.post('/api/devices/register/', {
            'tenant_token': str(self.tenant.registration_token),
            'installation_id': 'dddddddd-0000-4000-8000-000000000001',
            'chiffrement_disque': 'non',
        }, content_type='application/json', HTTP_HOST=HOTE)
        self.assertEqual(r.status_code, 201)
        self.assertEqual(Device.objects.get(installation_id='dddddddd-0000-4000-8000-000000000001').chiffrement_disque, 'non')
        r = self.client.post('/api/devices/register/', {
            'tenant_token': str(self.tenant.registration_token),
            'installation_id': 'dddddddd-0000-4000-8000-000000000002',
            'chiffrement_disque': 'peut-etre',
        }, content_type='application/json', HTTP_HOST=HOTE)
        self.assertEqual(r.status_code, 400)


# ── Étape 8 : récupération de la DEK (ADR-010) ──────────────────────────────

class RecuperationTests(BasePile):
    """Le portail reçoit l'état de la récupération et alerte la PME."""

    def annoncer(self, installation_id, **champs):
        return self.client.post('/api/devices/register/', {
            'tenant_token': str(self.tenant.registration_token),
            'installation_id': installation_id, **champs,
        }, content_type='application/json', HTTP_HOST=HOTE)

    def test_etat_enregistre_et_mis_a_jour(self):
        iid = 'eeeeeeee-0000-4000-8000-000000000001'
        self.assertEqual(self.annoncer(iid, recuperation='non_configuree').status_code, 201)
        self.assertEqual(Device.objects.get(installation_id=iid).recuperation, 'non_configuree')
        self.annoncer(iid, recuperation='configuree')
        self.assertEqual(Device.objects.get(installation_id=iid).recuperation, 'configuree')
        # Une annonce sans le champ ne l'efface pas.
        self.annoncer(iid)
        self.assertEqual(Device.objects.get(installation_id=iid).recuperation, 'configuree')

    def test_valeur_invalide_refusee(self):
        self.assertEqual(self.annoncer('eeeeeeee-0000-4000-8000-000000000002', recuperation='peut-etre').status_code, 400)

    def test_pire_etat_du_cluster_dans_l_espace_pme(self):
        moi = lambda: self.client.get('/api/tenants/me/', HTTP_HOST=HOTE).json()
        self.assertIsNone(moi()['etat_recuperation'])
        self.annoncer('eeeeeeee-0000-4000-8000-000000000003', recuperation='configuree')
        self.assertEqual(moi()['etat_recuperation'], 'configuree')
        self.annoncer('eeeeeeee-0000-4000-8000-000000000004', recuperation='reportee')
        self.assertEqual(moi()['etat_recuperation'], 'reportee')
        self.annoncer('eeeeeeee-0000-4000-8000-000000000004', recuperation='dek_differente')
        self.assertEqual(moi()['etat_recuperation'], 'dek_differente')
        self.assertIn('recuperation', moi()['devices'][0])

    def test_le_temoin_ne_compte_pas(self):
        self.annoncer('eeeeeeee-0000-4000-8000-000000000006', recuperation='configuree')
        Device.objects.create(tenant=self.tenant, installation_id='eeeeeeee-0000-4000-8000-000000000007',
                              node_kind='temoin', recuperation='non_configuree')
        self.assertEqual(self.client.get('/api/tenants/me/', HTTP_HOST=HOTE).json()['etat_recuperation'], 'configuree')


# ── S3d : HTTPS du nœud (ADR-014) ───────────────────────────────────────────

class EtatHttpsTests(BasePile):
    """Le portail apprend du nœud quel lien proposer."""

    IID = 'eeeeeeee-0000-4000-8000-000000000010'
    annoncer = RecuperationTests.annoncer

    def machine(self):
        return self.client.get('/api/tenants/me/', HTTP_HOST=HOTE).json()['devices'][0]

    def test_etat_enregistre_mis_a_jour_et_conserve(self):
        self.assertEqual(self.annoncer(self.IID, etat_https='transition', console_port=9002).status_code, 201)
        self.assertEqual((self.machine()['etat_https'], self.machine()['console_port']), ('transition', 9002))
        self.annoncer(self.IID, etat_https='seul', console_port=9003)
        # Une annonce sans ces champs (démarrage) ne les efface pas.
        self.annoncer(self.IID)
        self.assertEqual((self.machine()['etat_https'], self.machine()['console_port']), ('seul', 9003))

    def test_noeud_ancien(self):
        self.assertEqual(self.annoncer(self.IID).status_code, 201)
        self.assertEqual((self.machine()['etat_https'], self.machine()['console_port']), ('', None))

    def test_valeurs_invalides_refusees(self):
        for champs in ({'etat_https': 'oui'}, {'etat_https': ['seul']}, {'console_port': 0}, {'console_port': 65536},
                       {'console_port': True}, {'console_port': '9002/../x'}):
            self.assertEqual(self.annoncer(self.IID, **champs).status_code, 400, champs)
        self.assertFalse(Device.objects.filter(installation_id=self.IID).exists())


# ── Étape 5 : application rattachée à la licence ────────────────────────────

class PileDepuisLeCatalogueTests(BasePile):
    """Sans simulation : la pile reprend l'application validée de la licence."""

    def test_application_rattachee_puis_retiree(self):
        from applications.models import Application
        doc = yaml.safe_load(corps(self.compose()))
        self.assertNotIn('amane-application', doc['services'])
        app = Application.objects.create(nom='Facturation', editeur='Lumière', version='1.0',
                                         manifeste=valider(MANIFESTE_APP), statut=Application.VALIDEE)
        License.objects.filter(tenant=self.tenant).update(application=app)
        doc = yaml.safe_load(corps(self.compose()))
        self.assertEqual(doc['services']['amane-application']['image'], f'{HOTE}:5000/editeurs/facturation@{DIGEST}')
        # Le témoin n'héberge jamais l'application.
        self.assertNotIn('amane-application', yaml.safe_load(corps(self.compose('temoin')))['services'])
        Application.objects.filter(pk=app.pk).update(statut=Application.RETIREE)
        self.assertNotIn('amane-application', yaml.safe_load(corps(self.compose()))['services'])


# ── Étape 9 : jeton du relais propre au tenant (ADR-011) ────────────────────

SECRET_RELAIS = 'secret-de-test-du-relais-amane-0123456789'


class JetonRelaisTests(BasePile):
    """Le portail calcule le jeton comme le relais le vérifie, et le remet à
    la seule pile serveur du tenant."""

    def test_vecteur_commun_avec_le_relais(self):
        # Même valeur que `ss-crypto` (jeton_relais.rs, vecteur_commun_avec_le_portail).
        from tenants.relais import jeton_relais
        with override_settings(RELAY_SECRET=SECRET_RELAIS):
            self.assertEqual(
                jeton_relais('00000000-0000-0000-0000-000000000000'),
                '1122cac8a5f6cce94d90f49b21d7aee4cb844f27725ab56a57ae4f80764df4a5',
            )
            autre = Tenant.objects.create(name='Autre', email='autre@x.fr', employee_count=1,
                                          user=User.objects.create_user(username='autre', password='x'))
            self.assertNotEqual(jeton_relais(self.tenant.id), jeton_relais(autre.id))

    def test_jeton_dans_l_installeur_serveur_seulement(self):
        # F3 : le jeton n'est plus écrit dans le compose (téléchargeable avec
        # le seul jeton d'enregistrement) ; l'installeur serveur le dépose
        # dans le `.env`, protégé, et le compose le lit dans l'environnement.
        from tenants.relais import jeton_relais
        with override_settings(RELAY_SECRET=SECRET_RELAIS):
            attendu = jeton_relais(self.tenant.id)
            self.assertEqual(len(attendu), 64)
            env = yaml.safe_load(corps(self.compose()))['services']['ss-node']['environment']
            self.assertEqual(env['RELAY_AUTH_TOKEN'], '${RELAY_AUTH_TOKEN:-}')
            for type_machine in ('serveur', 'temoin'):
                texte = corps(self.compose(type_machine))
                self.assertNotIn(attendu, texte, type_machine)
                self.assertNotIn(SECRET_RELAIS, texte)
                self.assertNotIn(str(self.tenant.registration_token), texte)
            for os_type, (texte, _) in InstalleursTests.textes(self, 'serveur').items():
                self.assertIn(f'RELAY_AUTH_TOKEN={attendu}', texte, os_type)
            for os_type, (texte, _) in InstalleursTests.textes(self, 'temoin').items():
                self.assertNotIn(attendu, texte, os_type)

    def test_sans_secret_pas_de_jeton(self):
        with override_settings(RELAY_SECRET=''):
            for os_type, (texte, _) in InstalleursTests.textes(self, 'serveur').items():
                # Ligne présente, valeur vide (relais en mode ouvert).
                lignes = [l.strip() for l in texte.splitlines()]
                self.assertTrue({'RELAY_AUTH_TOKEN=', 'echo RELAY_AUTH_TOKEN='} & set(lignes), os_type)

    def test_tableau_de_bord_lit_la_topologie_avec_le_jeton(self):
        from unittest import mock
        from dashboard import relay
        from tenants.relais import jeton_relais
        vus = {}

        def faux_fetch(url, timeout=5, headers=None):
            vus[url] = headers or {}
            return {'nodes': []}

        with override_settings(RELAY_SECRET=SECRET_RELAIS, RELAY_URL='http://relais:8080'), \
                mock.patch.object(relay, '_fetch_json', side_effect=faux_fetch):
            relay.build_relay_status()
            url = f'http://relais:8080/api/nodes?tenant_id={self.tenant.id}'
            self.assertEqual(vus[url], {'x-relay-token': jeton_relais(self.tenant.id)})


class ManifesteDurciTests(TestCase):
    """D-05 — chemins de volume réservés et schémas d'URL de la base."""

    def _avec(self, **modif):
        m = json.loads(json.dumps(MANIFESTE_APP))
        m.update(modif)
        return m

    def test_volumes_sur_chemins_reserves_refuses(self):
        for chemin in ('/var/run/docker.sock', '/etc', '/etc/ssl', '/proc', '/sys/fs', '/dev',
                       '/usr/lib', '/bin', '/root', '/run', '/boot', '/var/lib/docker',
                       '/amane', '/amane/bin', '/amane/secrets-application'):
            with self.subTest(chemin=chemin), self.assertRaises(ManifesteInvalide):
                valider(self._avec(volumes=[{'nom': 'x', 'chemin': chemin}]))

    def test_chemins_non_normalises_refuses(self):
        for chemin in ('/data/../etc', '/data/./x', '/data//x', '/data/'):
            with self.subTest(chemin=chemin), self.assertRaises(ManifesteInvalide):
                valider(self._avec(volumes=[{'nom': 'x', 'chemin': chemin}]))

    def test_chemins_applicatifs_acceptes(self):
        # Préfixe proche d'un chemin réservé sans en être un : accepté.
        for chemin in ('/data', '/srv/app', '/var/lib/app', '/listmonk/uploads', '/migrations',
                       '/etcetera', '/opt/amane-data', '/home/app/fichiers'):
            with self.subTest(chemin=chemin):
                valider(self._avec(volumes=[{'nom': 'x', 'chemin': chemin}]))

    def test_schemas_de_la_base_limites_a_postgresql(self):
        for url in ('file:///etc/passwd', 'gopher://127.0.0.1:6379/_INFO', 'http://169.254.169.254/',
                    'mysql://{utilisateur}@{hote}/{base}', 'ftp://x'):
            with self.subTest(url=url), self.assertRaises(ManifesteInvalide):
                valider(self._avec(base_de_donnees={'variables': {'DATABASE_URL': url}}))
        for url in ('postgres://{utilisateur}:{mot_de_passe}@{hote}:{port}/{base}',
                    'postgresql://{utilisateur}@{hote}:{port}/{base}?sslmode=disable',
                    'postgresql+asyncpg://{utilisateur}@{hote}/{base}',
                    'jdbc:postgresql://{hote}:{port}/{base}',
                    '{hote}'):
            with self.subTest(url=url):
                valider(self._avec(base_de_donnees={'variables': {'DATABASE_URL': url}}))

    def test_manifestes_reels_du_depot_valides(self):
        racine = Path(__file__).resolve().parent.parent
        fichiers = [racine / 'ha-lab' / nom / 'manifeste.json'
                    for nom in ('app-egress', 'app-migrations', 'app-multi', 'listmonk')]
        presents = [f for f in fichiers if f.exists()]
        if not presents:
            self.skipTest('manifestes du laboratoire absents de ce checkout')
        for fichier in presents:
            with self.subTest(manifeste=fichier.parent.name):
                valider(json.loads(fichier.read_text(encoding='utf-8')))


class PortsDuClusterTests(BasePile):
    """F2 — etcd, PostgreSQL et Patroni publiés sur l'IP de la machine
    seulement, jamais sur toutes les interfaces ; pare-feu Windows limité au
    réseau local (et au réseau Tailscale du banc)."""

    textes = InstalleursTests.textes

    PORTS_CLUSTER = {'2379', '2380', '5432', '8008'}

    def _publications(self, type_machine):
        doc = yaml.safe_load(corps(self.compose(type_machine)))
        for nom, service in doc['services'].items():
            for publication in service.get('ports', []):
                yield nom, str(publication)

    def test_ports_du_cluster_lies_a_node_ip(self):
        for type_machine, attendus in (('serveur', self.PORTS_CLUSTER), ('temoin', {'2379', '2380'})):
            vus = set()
            for nom, publication in self._publications(type_machine):
                port = publication.rsplit(':', 1)[-1]
                if port in self.PORTS_CLUSTER:
                    vus.add(port)
                    with self.subTest(machine=type_machine, service=nom, publication=publication):
                        self.assertTrue(publication.startswith('${NODE_IP:?'), publication)
            self.assertEqual(vus, attendus, type_machine)

    def test_aucun_port_du_cluster_sur_toutes_les_interfaces(self):
        for type_machine in ('serveur', 'temoin'):
            for nom, publication in self._publications(type_machine):
                if publication.rsplit(':', 1)[-1] in self.PORTS_CLUSTER:
                    with self.subTest(machine=type_machine, publication=publication):
                        self.assertNotRegex(publication, r'^\d+:\d+$')
                        self.assertFalse(publication.startswith('0.0.0.0:'))

    def test_pare_feu_windows_limite_au_reseau_local(self):
        for type_machine in ('serveur', 'temoin'):
            texte = self.textes(type_machine)['windows'][0]
            regles = [l for l in texte.splitlines() if 'New-NetFirewallRule' in l]
            with self.subTest(machine=type_machine):
                self.assertTrue(regles)
                for regle in regles:
                    self.assertIn('-RemoteAddress LocalSubnet,100.64.0.0/10', regle)
                # Les règles ouvertes à tous des versions précédentes sont retirées.
                for nom in ('Amane-PME-etcd', 'Amane-PME-PostgreSQL', 'Amane-PME-Noeud'):
                    self.assertIn(f'netsh advfirewall firewall delete rule name="{nom}"', texte)
                self.assertNotIn('netsh advfirewall firewall add rule', texte)


class JetonEnTeteTests(BasePile):
    """S2a — le jeton d'enregistrement voyage dans l'en-tête `Authorization:
    Bearer`, plus dans l'URL (journaux d'accès, proxys, historique)."""

    textes = InstalleursTests.textes

    ROUTES = (
        '/api/devices/cluster-status/',
        '/api/tenants/pme/compose/',
        '/api/node-image/telecharger/',
    )

    def setUp(self):
        super().setUp()
        from django.core.cache import cache
        cache.clear()  # limites de tentatives (S1)

    def _entete(self, jeton):
        # Voie PME : aucune session éditeur, seul le jeton authentifie.
        self.client.logout()
        return {'HTTP_AUTHORIZATION': f'Bearer {jeton}'}

    def test_jeton_accepte_dans_l_en_tete(self):
        jeton = str(self.tenant.registration_token)
        r = self.client.get('/api/devices/cluster-status/', HTTP_HOST=HOTE, **self._entete(jeton))
        self.assertEqual(r.status_code, status.HTTP_200_OK, r.content)
        self.assertEqual(r.json()['tenant_name'], self.tenant.name)
        r = self.client.get('/api/tenants/pme/compose/', {'type': 'serveur'}, HTTP_HOST=HOTE, **self._entete(jeton))
        self.assertEqual(r.status_code, status.HTTP_200_OK)
        r = self.client.get('/api/node-image/telecharger/', HTTP_HOST=HOTE, **self._entete(jeton))
        self.assertNotIn(r.status_code, (400, 403), r.content)

    def test_mauvais_jeton_dans_l_en_tete_refuse(self):
        for route in self.ROUTES:
            with self.subTest(route=route):
                r = self.client.get(route, HTTP_HOST=HOTE, **self._entete('00000000-0000-4000-8000-000000000000'))
                self.assertEqual(r.status_code, status.HTTP_403_FORBIDDEN, r.content)
                r = self.client.get(route, HTTP_HOST=HOTE, **self._entete('pas-un-uuid'))
                self.assertEqual(r.status_code, status.HTTP_400_BAD_REQUEST, r.content)

    def test_sans_jeton_400(self):
        self.client.logout()
        for route in self.ROUTES:
            with self.subTest(route=route):
                self.assertEqual(self.client.get(route, HTTP_HOST=HOTE).status_code, 400)

    def test_jeton_dans_l_url_encore_accepte_mais_journalise(self):
        # Transition : les piles et images déjà installées l'envoient encore
        # dans l'URL. Accepté, avec un avertissement (sans le jeton).
        jeton = str(self.tenant.registration_token)
        self.client.logout()
        with self.assertLogs('tenants.jeton', level='WARNING') as journal:
            r = self.client.get('/api/devices/cluster-status/', {'token': jeton}, HTTP_HOST=HOTE)
        self.assertEqual(r.status_code, status.HTTP_200_OK)
        self.assertIn('/api/devices/cluster-status/', journal.output[0])
        self.assertNotIn(jeton, journal.output[0])

    def test_l_en_tete_l_emporte_sur_l_url(self):
        jeton = str(self.tenant.registration_token)
        r = self.client.get('/api/devices/cluster-status/', {'token': '00000000-0000-4000-8000-000000000000'},
                            HTTP_HOST=HOTE, **self._entete(jeton))
        self.assertEqual(r.status_code, status.HTTP_200_OK)

    def test_installeurs_n_envoient_plus_le_jeton_dans_l_url(self):
        for type_machine in ('serveur', 'temoin'):
            for os_type, (texte, _) in self.textes(type_machine).items():
                with self.subTest(os_type=os_type, machine=type_machine):
                    self.assertNotIn('token=', texte.replace('RELAY_AUTH_TOKEN=', '').replace('REGISTRATION_TOKEN=', ''))
                    self.assertIn('Authorization', texte)
                    self.assertIn('Bearer', texte)


class RotationJetonTests(BasePile):
    """S2b — le jeton d'enregistrement se régénère ; l'ancien reste accepté
    7 jours, le temps de relancer l'installeur sur chaque machine."""

    def setUp(self):
        super().setUp()
        from django.core.cache import cache
        cache.clear()  # limites de tentatives (S1)

    def _etat(self, jeton):
        self.client.logout()
        return self.client.get('/api/devices/cluster-status/', HTTP_HOST=HOTE,
                               HTTP_AUTHORIZATION=f'Bearer {jeton}').status_code

    def _annonce(self, jeton):
        self.client.logout()
        return self.client.post('/api/devices/register/', {
            'tenant_token': str(jeton), 'installation_id': 'f0000000-0000-4000-8000-000000000001',
        }, content_type='application/json', HTTP_HOST=HOTE).status_code

    def test_regenerer_remplace_le_jeton_et_garde_l_ancien_sept_jours(self):
        from datetime import timedelta
        from django.utils import timezone
        ancien = self.tenant.registration_token
        self.tenant.regenerer_jeton()
        self.tenant.refresh_from_db()
        self.assertNotEqual(self.tenant.registration_token, ancien)
        self.assertEqual(self.tenant.ancien_registration_token, ancien)
        restant = self.tenant.ancien_jeton_expire_le - timezone.now()
        self.assertTrue(timedelta(days=6, hours=23) < restant <= timedelta(days=7), restant)

    def test_ancien_et_nouveau_acceptes_pendant_le_recouvrement(self):
        ancien = self.tenant.registration_token
        self.tenant.regenerer_jeton()
        for jeton in (ancien, self.tenant.registration_token):
            with self.subTest(jeton=jeton):
                self.assertEqual(self._etat(jeton), 200)
        self.assertIn(self._annonce(ancien), (200, 201))
        self.assertEqual(self.client.get('/api/tenants/pme/compose/', HTTP_HOST=HOTE,
                                         HTTP_AUTHORIZATION=f'Bearer {ancien}').status_code, 200)

    def test_ancien_refuse_apres_le_recouvrement(self):
        from django.utils import timezone
        ancien = self.tenant.registration_token
        self.tenant.regenerer_jeton()
        Tenant.objects.filter(pk=self.tenant.pk).update(ancien_jeton_expire_le=timezone.now())
        self.assertEqual(self._etat(ancien), 403)
        self.assertEqual(self._annonce(ancien), 403)
        self.assertEqual(self._etat(self.tenant.registration_token), 200)

    def test_deux_rotations_le_plus_ancien_cesse_aussitot(self):
        premier = self.tenant.registration_token
        self.tenant.regenerer_jeton()
        deuxieme = self.tenant.registration_token
        self.tenant.regenerer_jeton()
        self.assertEqual(self._etat(premier), 403)
        self.assertEqual(self._etat(deuxieme), 200)
        self.assertEqual(self._etat(self.tenant.registration_token), 200)

    def test_la_pme_regenere_son_propre_jeton(self):
        ancien = self.tenant.registration_token
        r = self.client.post('/api/tenants/me/jeton/regenerer/', HTTP_HOST=HOTE)
        self.assertEqual(r.status_code, status.HTTP_200_OK, r.content)
        self.tenant.refresh_from_db()
        self.assertEqual(r.json()['registration_token'], str(self.tenant.registration_token))
        self.assertNotEqual(self.tenant.registration_token, ancien)
        self.assertIn('ancien_valide_jusqu_au', r.json())

    def test_l_editeur_regenere_le_jeton_d_un_tenant(self):
        editeur = User.objects.create_user(username='editeur-s2b', password='x', is_staff=True)
        self.client.force_login(editeur)
        ancien = self.tenant.registration_token
        r = self.client.post(f'/api/tenants/{self.tenant.pk}/regenerer-jeton/', HTTP_HOST=HOTE)
        self.assertEqual(r.status_code, status.HTTP_200_OK, r.content)
        self.tenant.refresh_from_db()
        self.assertNotEqual(self.tenant.registration_token, ancien)

    def test_rotation_refusee_sans_droit(self):
        ancien = self.tenant.registration_token
        # Une PME ne passe pas par la route éditeur, même pour son tenant.
        r = self.client.post(f'/api/tenants/{self.tenant.pk}/regenerer-jeton/', HTTP_HOST=HOTE)
        self.assertEqual(r.status_code, status.HTTP_403_FORBIDDEN)
        self.client.logout()
        r = self.client.post('/api/tenants/me/jeton/regenerer/', HTTP_HOST=HOTE)
        self.assertIn(r.status_code, (401, 403))
        self.tenant.refresh_from_db()
        self.assertEqual(self.tenant.registration_token, ancien)


class EcheanceLicenceTests(TestCase):
    """D-02b — échéance de la licence : alertes à J-30, J-7 et à l'expiration
    (décision du 2026-12-01). Même règle que l'annonce (D-02) : `expires_at`
    est le dernier jour valide."""

    def setUp(self):
        self.tenant = Tenant.objects.create(name='PME', email='pme-ech@pme.fr', employee_count=2)

    def _licence(self, jours, active=True):
        from datetime import timedelta
        echeance = None if jours is None else date.today() + timedelta(days=jours)
        return License.objects.create(tenant=self.tenant, plan='starter', seats=2, is_active=active,
                                      starts_at=date.today(), expires_at=echeance)

    def test_etats(self):
        cas = [
            (None, 'valide', None),
            (90, 'valide', 90),
            (30, 'j30', 30),
            (8, 'j30', 8),
            (7, 'j7', 7),
            (0, 'j7', 0),       # dernier jour valide
            (-1, 'expiree', -1),
        ]
        for jours, attendu, restants in cas:
            with self.subTest(jours=jours):
                License.objects.filter(tenant=self.tenant).delete()
                self._licence(jours)
                e = self.tenant.echeance_licence
                self.assertEqual(e['etat'], attendu)
                self.assertEqual(e['jours_restants'], restants)

    def test_sans_licence_active(self):
        self._licence(30, active=False)
        self.assertEqual(self.tenant.echeance_licence['etat'], 'aucune')

    def test_une_licence_valide_l_emporte_sur_une_expiree(self):
        self._licence(-10)
        self._licence(60)
        e = self.tenant.echeance_licence
        self.assertEqual((e['etat'], e['jours_restants']), ('valide', 60))

    def test_espace_pme_renvoie_l_echeance(self):
        user = User.objects.create_user(username='pme-ech', password='x')
        self.tenant.user = user
        self.tenant.save(update_fields=['user'])
        self._licence(5)
        self.client.force_login(user)
        e = self.client.get('/api/tenants/me/').json()['echeance_licence']
        self.assertEqual((e['etat'], e['jours_restants']), ('j7', 5))
        self.assertIsNotNone(e['expire_le'])

    def test_tableau_de_bord_compte_les_echeances(self):
        from datetime import timedelta
        self._licence(-1)
        autre = Tenant.objects.create(name='Autre', email='autre-ech@pme.fr', employee_count=1)
        License.objects.create(tenant=autre, plan='starter', seats=1, starts_at=date.today(),
                               expires_at=date.today() + timedelta(days=20))
        editeur = User.objects.create_user(username='editeur-ech', password='x', is_staff=True)
        self.client.force_login(editeur)
        stats = self.client.get('/api/dashboard/stats/').json()['stats']
        self.assertEqual(stats['licences_expirees'], 1)
        self.assertEqual(stats['licences_a_echeance'], 1)


class FichiersDeLaPileProtegesTests(BasePile):
    """F3 — le dossier d'installation (`.env` : jeton d'enregistrement et
    jeton du relais) n'est lisible que par root / SYSTEM et Administrateurs."""

    textes = InstalleursTests.textes

    def test_linux_dossier_et_fichiers_reserves_a_root(self):
        texte = self.textes()['linux'][0]
        creation = texte.index('mkdir -p "${INSTALL_DIR}"')
        restriction = texte.index('chmod 700 "${INSTALL_DIR}"')
        self.assertLess(creation, restriction)
        # Le dossier est fermé avant d'y écrire le moindre secret.
        self.assertLess(restriction, texte.index('> "${INSTALL_DIR}/.env"'))
        self.assertIn('chmod 600 "${INSTALL_DIR}/.env" "${INSTALL_DIR}/docker-compose.yml"', texte)

    def test_windows_heritage_coupe_system_et_administrateurs_seuls(self):
        texte = self.textes()['windows'][0]
        acl = [l for l in texte.splitlines() if l.startswith('icacls ')]
        self.assertEqual(len(acl), 1, acl)
        # SID plutôt que noms : « Administrateurs » / « Administrators »
        # selon la langue de Windows.
        self.assertIn('/inheritance:r', acl[0])
        self.assertIn('*S-1-5-18:(OI)(CI)F', acl[0])
        self.assertIn('*S-1-5-32-544:(OI)(CI)F', acl[0])
        self.assertNotIn('S-1-5-32-545', acl[0])  # Utilisateurs
        self.assertLess(texte.index('icacls '), texte.index(r'> "%INSTALL_DIR%\.env"'))


class PgAdminConfineTests(BasePile):
    """F1 — pgAdmin : outil local, désactivé par défaut, avec connexion."""

    textes = InstalleursTests.textes

    def setUp(self):
        super().setUp()
        self.doc = yaml.safe_load(corps(self.compose()))
        self.pgadmin = self.doc['services']['pgadmin']

    def test_desactive_par_defaut(self):
        # Profil Compose : `docker compose up -d` ne le démarre pas.
        self.assertEqual(self.pgadmin.get('profiles'), ['outils'])

    def test_publie_sur_la_boucle_locale_seulement(self):
        self.assertEqual(self.pgadmin['ports'], ['127.0.0.1:5050:80'])

    def test_connexion_et_mot_de_passe_maitre_exiges(self):
        env = self.pgadmin['environment']
        self.assertEqual(env['PGADMIN_CONFIG_SERVER_MODE'], 'True')
        self.assertEqual(env['PGADMIN_CONFIG_MASTER_PASSWORD_REQUIRED'], 'True')

    def test_seul_son_mot_de_passe_entre_dans_son_environnement(self):
        # Le fichier des secrets n'est lu que dans un sous-shell : le mot de
        # passe superutilisateur et celui de la réplication n'entrent pas dans
        # l'environnement de pgAdmin.
        commande = ' '.join(self.pgadmin['entrypoint'])
        self.assertIn('export PGADMIN_DEFAULT_PASSWORD="$$(', commande)
        self.assertNotRegex(commande, r'(^|; )\. /amane/secrets/postgresql\.env;')

    def test_pare_feu_sans_5050(self):
        for os_type, (texte, _) in self.textes().items():
            with self.subTest(os_type=os_type):
                self.assertNotIn('5050', ''.join(l for l in texte.splitlines(keepends=True)
                                                 if 'PORTS=' in l or 'netsh' in l))

    def test_installeurs_retirent_l_ancien_conteneur(self):
        # Mise à jour d'une machine déjà installée : l'ancien pgAdmin ouvert
        # doit disparaître avant le démarrage de la nouvelle pile.
        for os_type, (texte, _) in self.textes().items():
            with self.subTest(os_type=os_type):
                retrait = texte.index('docker rm -f pgadmin')
                self.assertLess(retrait, texte.index('docker compose up -d'))

    def test_installeurs_expliquent_l_activation(self):
        for os_type, (texte, _) in self.textes().items():
            with self.subTest(os_type=os_type):
                self.assertIn('--profile outils up -d pgadmin', texte)
                self.assertIn('http://127.0.0.1:5050', texte)

    def test_espace_pme_donne_l_adresse_locale_et_l_activation(self):
        donnees = self.client.get('/api/tenants/me/', HTTP_HOST=HOTE).json()['pgadmin']
        self.assertEqual(donnees['url'], 'http://127.0.0.1:5050')
        self.assertIn('--profile outils up -d pgadmin', donnees['activation'])
        self.assertNotIn('password', donnees)


class CaEditeurTests(BasePile):
    """S3b : l'autorité interne de l'éditeur (proxy TLS) est embarquée dans
    les installeurs, remise à curl et passée aux conteneurs qui joignent le
    portail ou le relais."""

    CA_TEST = Path(__file__).resolve().parent.parent / 'spike' / 'node' / 'tests-donnees' / 'ca-de-test.pem'

    def _avec_ca(self, contenu: bytes):
        dossier = tempfile.TemporaryDirectory()
        self.addCleanup(dossier.cleanup)
        chemin = Path(dossier.name) / 'root.crt'
        chemin.write_bytes(contenu)
        return override_settings(AMANE_CA_RACINE=str(chemin))

    def test_sans_ca_installeurs_inchanges(self):
        with override_settings(AMANE_CA_RACINE=''):
            for os_type, (texte, _) in InstalleursTests.textes(self).items():
                self.assertIn(f'http://{HOTE}:80', texte, os_type)
                self.assertRegex(texte, r'AMANE_CA_PEM_B64=""?\n', os_type)

    def test_ca_embarquee_et_remise_a_curl(self):
        import base64
        pem = self.CA_TEST.read_bytes()
        attendu = base64.b64encode(pem).decode('ascii')
        with self._avec_ca(pem):
            for type_machine in ('serveur', 'temoin'):
                for os_type, (texte, _) in InstalleursTests.textes(self, type_machine).items():
                    with self.subTest(os_type=os_type, machine=type_machine):
                        self.assertIn(attendu, texte)
                        self.assertRegex(texte, r'(?m)^(echo )?AMANE_CA_PEM_B64=')
                        # Chaque appel au portail passe par curl avec la CA.
                        appels = [l for l in texte.splitlines() if 'curl' in l and 'Authorization' in l]
                        self.assertTrue(appels)
                        for l in appels:
                            self.assertIn('CURL_CA', l)
                        code = [l for l in texte.splitlines() if not l.lstrip().startswith(('::', '#'))]
                        self.assertFalse([l for l in code if 'Invoke-RestMethod' in l])

    def test_jamais_de_cle_privee_distribuee(self):
        contenu = self.CA_TEST.read_bytes() + b'-----BEGIN PRIVATE KEY-----\nAAAA\n-----END PRIVATE KEY-----\n'
        with self._avec_ca(contenu):
            for os_type, (texte, _) in InstalleursTests.textes(self).items():
                self.assertNotIn('PRIVATE', texte, os_type)
                self.assertRegex(texte, r'AMANE_CA_PEM_B64=""?\n', os_type)
        with override_settings(AMANE_CA_RACINE='/n/existe/pas.crt'):
            for os_type, (texte, _) in InstalleursTests.textes(self).items():
                self.assertRegex(texte, r'AMANE_CA_PEM_B64=""?\n', os_type)

    def test_installeur_telecharge_en_https_joint_le_portail_en_https(self):
        for os_type in ('linux', 'windows'):
            r = self.client.get(f'/api/tenants/me/download/installer/{os_type}/', {'type': 'serveur'},
                                HTTP_HOST=HOTE, HTTP_X_FORWARDED_PROTO='https')
            self.assertIn(f'https://{HOTE}:443', corps(r), os_type)

    def test_conteneurs_qui_joignent_l_editeur_recoivent_la_ca(self):
        attendu = '${AMANE_CA_PEM_B64:-}'
        serveur = yaml.safe_load(corps(self.compose('serveur')))['services']
        for nom in ('amane-init', 'ss-node'):
            self.assertEqual(serveur[nom]['environment']['AMANE_CA_PEM_B64'], attendu, nom)
        temoin = yaml.safe_load(corps(self.compose('temoin')))['services']
        for nom in ('amane-init', 'amane-temoin'):
            self.assertEqual(temoin[nom]['environment']['AMANE_CA_PEM_B64'], attendu, nom)


# ── REG-01 / S4 : registre d'images en lecture seule, par tenant ────────────

RACINE = Path(__file__).resolve().parent.parent


class AccesRegistreTests(BasePile):
    """Le proxy TLS interroge `/api/registre/acces/` avant chaque requête au
    registre : un tenant ne lit que sa pile et son application."""

    def setUp(self):
        super().setUp()
        from applications.models import Application
        self.client.logout()
        self.app = Application.objects.create(
            nom='Facturation', editeur='Lumière', version='1.0',
            manifeste=valider(MANIFESTE_APP), statut=Application.VALIDEE)
        License.objects.filter(tenant=self.tenant).update(application=self.app)
        self.autre = Tenant.objects.create(name='Garage Ali', email='ali@garage.ma', employee_count=3)
        License.objects.create(tenant=self.autre, plan='starter', seats=2, starts_at=date.today())

    def demander(self, uri, tenant=None, jeton=None, methode='GET', entete=None):
        import base64
        if entete is None and tenant is not None:
            paire = f'{tenant.pk}:{jeton or tenant.registration_token}'
            entete = 'Basic ' + base64.b64encode(paire.encode()).decode()
        plus = {'HTTP_AUTHORIZATION': entete} if entete else {}
        return self.client.get('/api/registre/acces/', HTTP_HOST=HOTE,
                               HTTP_X_FORWARDED_METHOD=methode, HTTP_X_FORWARDED_URI=uri, **plus)

    def test_sans_identifiants_valides_defi_basic(self):
        import base64
        jeton_d_un_autre = 'Basic ' + base64.b64encode(
            f'{self.tenant.pk}:{self.autre.registration_token}'.encode()).decode()
        for entete in ('', 'Basic', 'Basic %%%', 'Basic ' + base64.b64encode(b'a:b').decode(),
                       'Basic ' + base64.b64encode(b'\xff\xfe').decode(),
                       f'Bearer {self.tenant.registration_token}', jeton_d_un_autre):
            with self.subTest(entete=entete):
                r = self.demander('/v2/', entete=entete)
                self.assertEqual(r.status_code, 401)
                self.assertTrue(r['WWW-Authenticate'].startswith('Basic '))

    def test_pile_et_application_du_tenant(self):
        for uri in ('/v2/', f'/v2/amane/noeud/manifests/{DIGEST}', f'/v2/amane/etcd/blobs/{DIGEST}',
                    f'/v2/editeurs/facturation/manifests/{DIGEST}', '/v2/ss-node/manifests/v3',
                    # Docker 29 : un refus ici fait échouer le téléchargement.
                    f'/v2/amane/noeud/referrers/{DIGEST}',
                    f'/v2/amane/noeud/referrers/{DIGEST}?artifactType=application%2Fvnd.in-toto%2Bjson'):
            for methode in ('GET', 'HEAD'):
                self.assertEqual(self.demander(uri, self.tenant, methode=methode).status_code, 200, uri)

    def test_application_d_un_autre_tenant_refusee(self):
        uri = f'/v2/editeurs/facturation/manifests/{DIGEST}'
        self.assertEqual(self.demander(uri, self.autre).status_code, 403)
        self.assertEqual(self.demander(uri.replace('manifests', 'referrers'), self.autre).status_code, 403)
        self.assertEqual(self.demander(f'/v2/amane/noeud/manifests/{DIGEST}', self.autre).status_code, 200)
        # Application retirée du catalogue : plus lisible par son tenant.
        type(self.app).objects.filter(pk=self.app.pk).update(statut=self.app.RETIREE)
        self.assertEqual(self.demander(uri, self.tenant).status_code, 403)

    def test_jamais_d_ecriture(self):
        for methode in ('PUT', 'POST', 'PATCH', 'DELETE', ''):
            r = self.demander(f'/v2/amane/noeud/manifests/{DIGEST}', self.tenant, methode=methode)
            self.assertEqual(r.status_code, 403, methode)

    def test_chemins_detournes_refuses(self):
        for uri in ('', '/v2/_catalog', '/v2/amane/noeud/tags/list', '/v2/amane/noeud/blobs/uploads/',
                    f'/v2/amane/noeud/../../editeurs/autre/manifests/{DIGEST}',
                    f'/v2/amane/noeud/%2e%2e/%2e%2e/editeurs/autre/manifests/{DIGEST}',
                    f'/v2//amane/noeud/manifests/{DIGEST}', f'/v2/amane/noeud/manifests/{DIGEST}?x=1',
                    f'/v2/amane/noeud/manifests/{DIGEST}\n', '/v2/amane/noeud-prive/manifests/v1'):
            with self.subTest(uri=uri):
                self.assertEqual(self.demander(uri, self.tenant).status_code, 403)

    def test_rotation_et_tenant_desactive(self):
        ancien = self.tenant.registration_token
        tenant = Tenant.objects.get(pk=self.tenant.pk)
        tenant.regenerer_jeton()
        self.assertEqual(self.demander('/v2/', tenant).status_code, 200)
        self.assertEqual(self.demander('/v2/', tenant, jeton=ancien).status_code, 200)  # recouvrement
        tenant.regenerer_jeton()
        self.assertEqual(self.demander('/v2/', tenant, jeton=ancien).status_code, 401)
        Tenant.objects.filter(pk=tenant.pk).update(is_active=False)
        self.assertEqual(self.demander('/v2/', tenant).status_code, 401)

    def test_pile_non_publiee_n_ouvre_rien_de_plus(self):
        (Path(self.media.name) / 'node-images' / 'pile.json').unlink()
        self.assertEqual(self.demander(f'/v2/amane/noeud/manifests/{DIGEST}', self.tenant).status_code, 403)
        self.assertEqual(self.demander(f'/v2/editeurs/facturation/manifests/{DIGEST}', self.tenant).status_code, 200)


class RegistreTlsTests(BasePile):
    """REGISTRE_TLS : piles et installeurs passent par le registre en HTTPS."""

    def test_desactive_par_defaut(self):
        for os_type, (texte, _) in InstalleursTests.textes(self).items():
            self.assertIn('insecure-registries', texte, os_type)
            self.assertNotIn('docker login', texte, os_type)

    @override_settings(REGISTRE_TLS=True)
    def test_images_sans_port(self):
        for type_machine in ('serveur', 'temoin'):
            for nom, service in yaml.safe_load(corps(self.compose(type_machine)))['services'].items():
                self.assertTrue(service['image'].startswith(f'{HOTE}/amane/'), nom)

    @override_settings(REGISTRE_TLS=True)
    def test_installeurs(self):
        for type_machine in ('serveur', 'temoin'):
            for os_type, (texte, _) in InstalleursTests.textes(self, type_machine).items():
                with self.subTest(os_type=os_type, machine=type_machine):
                    self.assertNotIn('insecure-registries', texte)
                    self.assertIn('certs.d', texte)
                    self.assertIn(f'-u {self.tenant.pk}', texte.replace('"', ''))
                    # Le jeton passe par l'entrée standard, jamais en argument.
                    for ligne in texte.splitlines():
                        if 'docker login' in ligne:
                            self.assertIn('--password-stdin', ligne)
                    self.assertLess(texte.index('docker login'), texte.index('docker compose --profile outils pull'))
                    self.assertIn('docker logout', texte)
                    # L'autorité de l'éditeur ne devient jamais une autorité
                    # de confiance de toute la machine.
                    for interdit in ('certutil', 'Import-Certificate', 'update-ca', '/usr/local/share/ca-certificates'):
                        self.assertNotIn(interdit, texte)
                    if os_type == 'windows':
                        self.assertTrue(texte.isascii())


class PortsDeLEditeurTests(TestCase):
    """ED-01, REG-01 : la pile de l'éditeur n'expose au réseau que ce que les
    PME joignent."""

    # 5173 se ferme avec la bascule HTTPS (S3c).
    OUVERTS = {'frontend': {'80'}, 'proxy-tls': {'443', '8443', '5000'}}

    def test_seuls_la_console_et_le_proxy_sont_sur_le_reseau(self):
        services = yaml.safe_load((RACINE / 'docker-compose.yml').read_text(encoding='utf-8'))['services']
        for nom, service in services.items():
            for port in service.get('ports', []):
                if str(port).startswith('127.0.0.1:'):
                    continue
                self.assertIn(str(port).rsplit(':', 1)[1], self.OUVERTS.get(nom, set()), f'{nom} : {port}')


@override_settings(CACHES={'default': {'BACKEND': 'django.core.cache.backends.dummy.DummyCache'}})
class MaillageTests(BasePile):
    """F2b — machines reliées par WireGuard : aucun port TCP du cluster publié,
    clé et code hors de portée du portail et des autres conteneurs."""

    textes = InstalleursTests.textes

    def setUp(self):
        super().setUp()
        ecrire_manifeste(self.media.name, MANIFESTE_2)
        Tenant.objects.filter(pk=self.tenant.pk).update(maillage=True)
        self.tenant.refresh_from_db()

    def test_refuse_tant_que_l_image_ne_le_connait_pas(self):
        ecrire_manifeste(self.media.name, MANIFESTE)
        for type_machine in ('serveur', 'temoin'):
            self.assertEqual(self.compose(type_machine).status_code, status.HTTP_503_SERVICE_UNAVAILABLE)

    def pile(self, type_machine):
        return yaml.safe_load(corps(self.compose(type_machine)))

    def test_seul_le_tunnel_est_publie(self):
        for type_machine, attendus in (
            ('serveur', {'amane-maillage': ['${NODE_IP:?NODE_IP absent du .env}:51820:51820/udp'],
                         'ss-node': ['${WEB_PORT:-9001}:${WEB_PORT:-9001}',
                                     '${CONSOLE_PORT:-9002}:${CONSOLE_PORT:-9002}'],
                         'pgadmin': ['127.0.0.1:5050:80']}),
            ('temoin', {'amane-maillage': ['${NODE_IP:?NODE_IP absent du .env}:51820:51820/udp']}),
        ):
            services = self.pile(type_machine)['services']
            self.assertEqual({n: s['ports'] for n, s in services.items() if s.get('ports')}, attendus)

    def test_tunnel_sans_privilege_et_secrets_isoles(self):
        for type_machine in ('serveur', 'temoin'):
            services = self.pile(type_machine)['services']
            tunnel = services['amane-maillage']
            self.assertEqual(tunnel['cap_drop'], ['ALL'])
            self.assertNotIn('cap_add', tunnel)
            self.assertTrue(tunnel['read_only'])
            montes = [n for n, s in services.items()
                      if any(str(v).startswith('maillage-prive:') for v in s.get('volumes', []))]
            self.assertEqual(montes, ['amane-maillage'])
            for nom, s in services.items():
                for v in s.get('volumes', []):
                    if v.startswith('maillage:') and nom != 'amane-maillage':
                        self.assertTrue(v.endswith(':ro'), (nom, v))

    def test_adresses_annoncees_dans_le_tunnel(self):
        services = self.pile('serveur')['services']
        pg = services['amane-postgresql']
        self.assertNotIn('RESTAPI_CONNECT_ADDRESS', pg['environment'])
        self.assertNotIn('PG_CONNECT_ADDRESS', pg['environment'])
        self.assertIn('. /amane/maillage/maillage.env; exec /bin/sh /launch.sh init', pg['command'][-1])
        for type_machine in ('serveur', 'temoin'):
            init = self.pile(type_machine)['services']['amane-init']
            self.assertIn('-maillage=/amane/maillage', init['command'])
            self.assertEqual(init['depends_on'], {'amane-maillage': {'condition': 'service_healthy'}})
        self.assertNotIn('-postgresql=amane-postgresql', self.pile('temoin')['services']['amane-maillage']['command'])

    def test_application_hebergee_hors_du_tunnel(self):
        self.assertEqual(self.pile('serveur')['services']['amane-maillage']['networks'], ['amane'])

    def test_installeurs(self):
        for type_machine in ('serveur', 'temoin'):
            textes = self.textes(type_machine)
            linux, windows = textes['linux'][0], textes['windows'][0]
            self.assertIn('PORTS="51820/udp"', linux)
            self.assertNotRegex(linux, r'PORTS="[^"]*(2379|5432|8008)')
            self.assertIn('-Protocol UDP -LocalPort 51820 -RemoteAddress LocalSubnet,100.64.0.0/10', windows)
            self.assertNotRegex(windows, r'-LocalPort (2379|5432)')
            windows.encode('ascii')
            self.assertLess(linux.index('mkdir -p /etc/docker'), linux.index('-f "$DAEMON_JSON"'))
            for texte in (linux, windows):
                self.assertIn('-enregistrer-code', texte)
                # Un tunnel refusé redémarre en boucle : retiré avant la saisie,
                # sinon relancer l'installeur avec le bon code échouait encore.
                self.assertLess(texte.index('docker rm -f amane-maillage'), texte.index('-enregistrer-code'))
                self.assertIn('-afficher-code', texte)
                self.assertNotIn('{%', texte)

    def test_sans_maillage_la_pile_est_inchangee(self):
        Tenant.objects.filter(pk=self.tenant.pk).update(maillage=False)
        for type_machine in ('serveur', 'temoin'):
            textes = [corps(self.compose(type_machine))] + [t[0] for t in self.textes(type_machine).values()]
            for texte in textes:
                self.assertNotIn('51820', texte)
                self.assertNotIn('amane-maillage', texte)

    def test_mode_choisi_a_la_creation(self):
        def creer(email):
            return Tenant.objects.create(name='X', email=email, employee_count=1).maillage
        self.assertFalse(creer('a@x.fr'))
        with override_settings(MAILLAGE_WIREGUARD=True):
            self.assertTrue(creer('b@x.fr'))

    def test_mode_fige_avec_des_machines_actives(self):
        self.tenant.maillage = False
        self.tenant.clean()
        machine = Device.objects.create(tenant=self.tenant, installation_id=uuid.uuid4())
        with self.assertRaises(ValidationError):
            self.tenant.clean()
        Device.objects.filter(pk=machine.pk).update(is_active=False)
        self.tenant.clean()


@override_settings(CACHES={'default': {'BACKEND': 'django.core.cache.backends.dummy.DummyCache'}})
class BoiteMaillageTests(TestCase):
    """F2b — le portail range des annonces opaques, dans l'ordre où elles
    changent, et chaque tenant ne voit que les siennes."""

    URL = '/api/devices/maillage/'

    def setUp(self):
        self.a = Tenant.objects.create(name='A', email='a@a.fr', employee_count=1)
        self.b = Tenant.objects.create(name='B', email='b@b.fr', employee_count=1)

    @staticmethod
    def cle(n):
        return base64.b64encode(bytes([n]) * 32).decode()

    @staticmethod
    def annonce(texte):
        return f'{texte}.' + 'S' * 43

    def lire(self, tenant):
        return self.client.get(self.URL, HTTP_AUTHORIZATION=f'Bearer {tenant.registration_token}').json()['annonces']

    def publier(self, tenant, cle, annonce, **extra):
        return self.client.post(self.URL, {'cle': cle, 'annonce': annonce}, content_type='application/json',
                                HTTP_AUTHORIZATION=f'Bearer {tenant.registration_token}', **extra)

    def test_ordre_des_modifications(self):
        un, deux, trois = (self.annonce(x) for x in ('un', 'deux', 'trois'))
        self.publier(self.a, self.cle(1), un)
        r = self.publier(self.a, self.cle(2), deux)
        self.assertEqual((r.status_code, r.json()['annonces']), (200, [un, deux]))
        # Identique : garde sa place. Modifiée : passe en dernier.
        self.assertEqual(self.publier(self.a, self.cle(1), un).json()['annonces'], [un, deux])
        self.assertEqual(self.publier(self.a, self.cle(1), trois).json()['annonces'], [deux, trois])

    def test_cloisonnement_des_tenants(self):
        self.publier(self.a, self.cle(1), self.annonce('a'))
        self.publier(self.b, self.cle(1), self.annonce('b'))
        self.assertEqual(self.lire(self.a), [self.annonce('a')])
        self.assertEqual(self.lire(self.b), [self.annonce('b')])

    def test_jeton_exige_dans_l_en_tete(self):
        self.assertEqual(self.client.get(self.URL).status_code, 400)
        self.assertEqual(self.client.get(self.URL, {'token': str(self.a.registration_token)}).status_code, 400)
        self.assertEqual(self.client.get(self.URL, HTTP_AUTHORIZATION='Bearer pas-un-uuid').status_code, 400)
        self.assertEqual(self.client.get(self.URL, HTTP_AUTHORIZATION=f'Bearer {uuid.uuid4()}').status_code, 403)
        Tenant.objects.filter(pk=self.a.pk).update(is_active=False)
        self.assertEqual(self.client.get(self.URL, HTTP_AUTHORIZATION=f'Bearer {self.a.registration_token}').status_code, 403)

    def test_corps_invalide(self):
        bonne = self.annonce('x')
        for cle, annonce in (
            ('', bonne), ('abc', bonne), (None, bonne), (['x'], bonne), ('é' * 44, bonne), ('A' * 44, bonne),
            (self.cle(1), ''), (self.cle(1), 'sans-sceau'), (self.cle(1), 'a' * 2000 + '.' + 'S' * 43),
            (self.cle(1), '<script>.' + 'S' * 43), (self.cle(1), bonne + '\n'), (self.cle(1), None), (self.cle(1), {}),
        ):
            with self.subTest(cle=cle, annonce=str(annonce)[:20]):
                self.assertEqual(self.publier(self.a, cle, annonce).status_code, 400)
        self.assertEqual(self.lire(self.a), [])

    def test_nombre_borne(self):
        with mock.patch('devices.api_maillage.ANNONCES_MAX', 2):
            for n in (1, 2):
                self.assertEqual(self.publier(self.a, self.cle(n), self.annonce('x')).status_code, 200)
            self.assertEqual(self.publier(self.a, self.cle(3), self.annonce('x')).status_code, 409)
            # Une machine déjà annoncée peut toujours se mettre à jour.
            self.assertEqual(self.publier(self.a, self.cle(1), self.annonce('y')).status_code, 200)
            self.assertEqual(self.publier(self.b, self.cle(3), self.annonce('x')).status_code, 200)


@override_settings(CACHES={'default': {'BACKEND': 'django.core.cache.backends.dummy.DummyCache'}})
class MoindrePrivilegeTests(BasePile):
    """F4b, F3b, F1b — aucun conteneur durable en root, aucune capacité, jeton
    hors des arguments, pgAdmin sans les secrets du cluster."""

    textes = InstalleursTests.textes

    def setUp(self):
        super().setUp()
        ecrire_manifeste(self.media.name, MANIFESTE_2)

    def piles(self):
        for maillage in (False, True):
            Tenant.objects.filter(pk=self.tenant.pk).update(maillage=maillage)
            for type_machine in ('serveur', 'temoin'):
                with self.subTest(maillage=maillage, machine=type_machine):
                    yield type_machine, yaml.safe_load(corps(self.compose(type_machine)))

    def test_sans_root_ni_capacite(self):
        # Images qui déclarent elles-mêmes un compte non root.
        par_image = {'amane-orchestrateur', 'amane-temoin', 'amane-maillage', 'amane-haproxy', 'pgadmin'}
        ajouts = {'pgadmin': ['NET_BIND_SERVICE'], 'amane-init': ['CHOWN', 'DAC_OVERRIDE', 'FOWNER']}
        for _, pile in self.piles():
            for nom, service in pile['services'].items():
                self.assertEqual(service['security_opt'], ['no-new-privileges:true'], nom)
                self.assertEqual(service['cap_drop'], ['ALL'], nom)
                self.assertEqual(service.get('cap_add', []), ajouts.get(nom, []), nom)
                if nom == 'amane-init':
                    self.assertEqual((service['user'], service['restart']), ('0', 'no'))
                elif nom in par_image:
                    self.assertNotIn('user', service, nom)
                else:
                    self.assertRegex(service['user'], r'^[1-9][0-9]*:[1-9][0-9]*$', nom)

    def test_volumes_remis_au_compte_qui_s_en_sert(self):
        for type_machine, pile in self.piles():
            services = pile['services']
            init = services['amane-init']
            chemins = dict(v.split(':')[:2] for v in init['volumes'])
            remis = dict(a.removeprefix('-proprietaire=').split('=') for a in init['command']
                         if a.startswith('-proprietaire='))
            attendus = {'etcd-data': 'amane-etcd'}
            if type_machine == 'serveur':
                attendus.update({'node-data': 'ss-node', 'pg-data': 'amane-postgresql'})
            self.assertEqual({v: remis[chemins[v]] for v in attendus},
                             {v: services[s]['user'] for v, s in attendus.items()})
            self.assertEqual(len(remis), len(attendus))

    def test_jeton_hors_des_arguments(self):
        for type_machine, pile in self.piles():
            for nom, service in pile['services'].items():
                self.assertNotIn('REGISTRATION_TOKEN', str(service.get('command')), nom)
            for nom in ('amane-init',) + (('amane-temoin',) if type_machine == 'temoin' else ()):
                self.assertEqual(pile['services'][nom]['environment']['AMANE_JETON'], '${REGISTRATION_TOKEN}')

    def test_pgadmin_sans_les_secrets_du_cluster(self):
        for type_machine, pile in self.piles():
            if type_machine == 'temoin':
                continue
            services = pile['services']
            self.assertEqual(services['pgadmin']['volumes'],
                             ['pgadmin-data:/var/lib/pgadmin', 'secrets-pgadmin:/amane/secrets-pgadmin:ro'])
            self.assertNotIn('/amane/secrets/', ' '.join(services['pgadmin']['entrypoint']))
            self.assertIn('-secrets-pgadmin=/amane/secrets-pgadmin/pgadmin.env', services['amane-orchestrateur']['command'])
            self.assertIn('-dossier-secrets-pgadmin=/amane/secrets-pgadmin', services['amane-init']['command'])
            for nom in ('amane-init', 'amane-orchestrateur'):
                self.assertIn('secrets-pgadmin:/amane/secrets-pgadmin', services[nom]['volumes'])
            self.assertIn('secrets-pgadmin', pile['volumes'])

    def test_image_anterieure_options_inconnues_absentes(self):
        """Un drapeau inconnu arrête l'amorçage, donc toute la pile."""
        for niveau in (None, 1, '2', True):
            ecrire_manifeste(self.media.name, MANIFESTE if niveau is None else {**MANIFESTE, 'niveau': niveau})
            for type_machine in ('serveur', 'temoin'):
                texte = corps(self.compose(type_machine))
                for option in ('-proprietaire', 'secrets-pgadmin', 'AMANE_JETON', 'cap_add', '10003'):
                    self.assertNotIn(option, texte, (niveau, type_machine))
                self.assertIn('-jeton=${REGISTRATION_TOKEN}', texte)

    def test_installeurs_arretent_une_pile_encore_en_root(self):
        for type_machine in ('serveur', 'temoin'):
            for systeme, textes in self.textes(type_machine).items():
                texte = textes[0]
                self.assertIn('u={{.Config.User}}', texte, systeme)
                self.assertLess(texte.index('docker compose stop'), texte.index('docker compose up -d'), systeme)


class BasculeHttpsTests(BasePile):
    """S3c — HTTPS seul : redirection, cookies, et refus d'une bascule à moitié
    faite."""

    COMPLET = dict(HTTPS_SEUL=True, RELAY_URL='https://192.168.7.7:8443', SECURE_SSL_HOST='192.168.7.7',
                   REGISTRE_TLS=True, SESSION_COOKIE_SECURE=True, CSRF_COOKIE_SECURE=True, PROXYS_AMONT=1)

    def erreurs(self, **reglages):
        from config.verifications import https_complet
        with override_settings(**{**self.COMPLET, **reglages}):
            return [e.msg for e in https_complet(None)]

    def test_configuration_complete_ou_refusee(self):
        self.assertEqual(self.erreurs(), [])
        for reglage, valeur in (('RELAY_URL', 'http://192.168.7.7:8080'), ('SECURE_SSL_HOST', None),
                                ('REGISTRE_TLS', False), ('SESSION_COOKIE_SECURE', False),
                                ('CSRF_COOKIE_SECURE', False), ('PROXYS_AMONT', 0)):
            with self.subTest(reglage=reglage):
                self.assertEqual(len(self.erreurs(**{reglage: valeur})), 1)
        self.assertEqual(self.erreurs(HTTPS_SEUL=False, RELAY_URL='http://x'), [])

    def test_verification_enregistree_au_demarrage(self):
        from django.core.checks import run_checks
        with override_settings(**{**self.COMPLET, 'RELAY_URL': 'http://x'}):
            self.assertIn('amane.E001', [e.id for e in run_checks()])

    def test_http_renvoye_vers_le_proxy_tls(self):
        url = '/api/tenants/me/download/installer/linux/?type=serveur'
        with override_settings(SECURE_SSL_REDIRECT=True, SECURE_SSL_HOST='192.168.7.7'):
            r = self.client.get(url, HTTP_HOST=HOTE + ':5173')
            self.assertEqual((r.status_code, r['Location']), (301, f'https://192.168.7.7{url}'))
            r = self.client.get(url, HTTP_HOST=HOTE, HTTP_X_FORWARDED_PROTO='https')
            self.assertEqual(r.status_code, 200)

    def test_images_qui_ignorent_l_autorite_refusees_en_https(self):
        """Leurs conteneurs ne joindraient ni le portail ni le relais."""
        ca = CaEditeurTests.CA_TEST
        with override_settings(AMANE_CA_RACINE=str(ca)):
            def compose(**entetes):
                return self.client.get('/api/tenants/me/download/compose/', HTTP_HOST=HOTE, **entetes).status_code
            self.assertEqual(compose(), 200)
            self.assertEqual(compose(HTTP_X_FORWARDED_PROTO='https'), 503)
            ecrire_manifeste(self.media.name, MANIFESTE_2)
            self.assertEqual(compose(HTTP_X_FORWARDED_PROTO='https'), 200)
