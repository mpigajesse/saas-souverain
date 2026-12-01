"""Tests de l'annonce des machines (`POST /api/devices/register/`)."""
from datetime import date, timedelta

from django.test import TestCase
from rest_framework import status

from devices.models import Device
from licenses.models import License
from tenants.models import Tenant

URL_REGISTER = '/api/devices/register/'
INSTALLATION_A = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'


def _tenant_avec_licence(nom: str, courriel: str) -> Tenant:
    tenant = Tenant.objects.create(name=nom, email=courriel, employee_count=5)
    License.objects.create(tenant=tenant, plan='starter', seats=5,
                           starts_at=date.today(), expires_at=date.today() + timedelta(days=30))
    return tenant


class UsurpationInstallationTests(TestCase):
    """D-01 : une installation n'est modifiable qu'avec le jeton de son tenant."""

    @classmethod
    def setUpTestData(cls):
        cls.tenant_a = _tenant_avec_licence('PME A', 'a@pme.fr')
        cls.tenant_b = _tenant_avec_licence('PME B', 'b@pme.fr')
        cls.machine_a = Device.objects.create(
            tenant=cls.tenant_a, installation_id=INSTALLATION_A,
            hostname='machine-a', node_addr='192.168.1.10:9001',
            node_role='primary', is_active=True,
        )

    def _annoncer(self, tenant, **champs):
        corps = {'tenant_token': str(tenant.registration_token), 'installation_id': INSTALLATION_A}
        corps.update(champs)
        return self.client.post(URL_REGISTER, corps, content_type='application/json')

    def test_jeton_d_un_autre_tenant_refuse_sans_modification(self):
        r = self._annoncer(self.tenant_b, hostname='machine-pirate',
                           node_addr='10.0.0.9:9001', node_role='standby')
        self.assertEqual(r.status_code, status.HTTP_403_FORBIDDEN, r.content)
        self.assertEqual(r.json()['reason'], 'installation_refusee')
        # Le motif ne révèle pas que l'installation existe chez un autre client.
        self.assertNotIn('PME A', r.content.decode())
        self.machine_a.refresh_from_db()
        self.assertEqual(self.machine_a.tenant_id, self.tenant_a.id)
        self.assertEqual(self.machine_a.hostname, 'machine-a')
        self.assertEqual(self.machine_a.node_addr, '192.168.1.10:9001')
        self.assertEqual(self.machine_a.node_role, 'primary')
        self.assertFalse(Device.objects.filter(tenant=self.tenant_b).exists())

    def test_jeton_du_bon_tenant_met_a_jour(self):
        r = self._annoncer(self.tenant_a, hostname='machine-a-renommee', node_addr='192.168.1.11:9001')
        self.assertIn(r.status_code, (status.HTTP_200_OK, status.HTTP_201_CREATED), r.content)
        self.machine_a.refresh_from_db()
        self.assertEqual(self.machine_a.hostname, 'machine-a-renommee')
        self.assertEqual(self.machine_a.node_addr, '192.168.1.11:9001')


class LicenceExpireeTests(TestCase):
    """D-02 : seule une licence active **et** non expirée autorise l'annonce."""

    def _tenant(self, *licences):
        tenant = Tenant.objects.create(name='PME', email='pme@pme.fr', employee_count=2)
        for est_active, expiration in licences:
            License.objects.create(tenant=tenant, plan='starter', seats=5, is_active=est_active,
                                   starts_at=date.today() - timedelta(days=60), expires_at=expiration)
        return tenant

    def _annoncer(self, tenant):
        return self.client.post(URL_REGISTER, {
            'tenant_token': str(tenant.registration_token),
            'installation_id': 'b0000000-0000-4000-8000-000000000001',
        }, content_type='application/json')

    def test_expiree_hier_refusee_sans_creer_de_machine(self):
        tenant = self._tenant((True, date.today() - timedelta(days=1)))
        r = self._annoncer(tenant)
        self.assertEqual(r.status_code, status.HTTP_403_FORBIDDEN, r.content)
        self.assertEqual(r.json()['reason'], 'license_expired')
        self.assertFalse(Device.objects.filter(tenant=tenant).exists())

    def test_expire_aujourd_hui_encore_valide(self):
        r = self._annoncer(self._tenant((True, date.today())))
        self.assertEqual(r.status_code, status.HTTP_201_CREATED, r.content)

    def test_sans_date_d_expiration_valide(self):
        r = self._annoncer(self._tenant((True, None)))
        self.assertEqual(r.status_code, status.HTTP_201_CREATED, r.content)

    def test_licence_inactive_prioritaire(self):
        r = self._annoncer(self._tenant((False, date.today() + timedelta(days=10))))
        self.assertEqual(r.status_code, status.HTTP_403_FORBIDDEN, r.content)
        self.assertEqual(r.json()['reason'], 'no_license')

    def test_licence_renouvelee_l_emporte_sur_l_expiree(self):
        # Une ancienne licence expirée plus récente ne masque pas une licence valide.
        tenant = self._tenant((True, date.today() + timedelta(days=30)))
        License.objects.create(tenant=tenant, plan='pro', seats=5, is_active=True,
                               starts_at=date.today() - timedelta(days=60),
                               expires_at=date.today() - timedelta(days=1))
        r = self._annoncer(tenant)
        self.assertEqual(r.status_code, status.HTTP_201_CREATED, r.content)


class SiegesTests(TestCase):
    """D-03 : le quota de sièges est contrôlé avant la création de la machine.
    La concurrence elle-même est couverte par `tools/run_d_tests.py D03` sur
    PostgreSQL (`AMANE_DTESTS_PG=1`)."""

    def setUp(self):
        self.tenant = Tenant.objects.create(name='PME', email='pme@pme.fr', employee_count=1)
        License.objects.create(tenant=self.tenant, plan='starter', seats=1, starts_at=date.today())

    def _annoncer(self, installation_id, **champs):
        corps = {'tenant_token': str(self.tenant.registration_token), 'installation_id': installation_id}
        corps.update(champs)
        return self.client.post(URL_REGISTER, corps, content_type='application/json')

    def test_machine_en_trop_refusee_sans_etre_enregistree(self):
        self.assertEqual(self._annoncer('e0000000-0000-4000-8000-000000000001').status_code, 201)
        r = self._annoncer('e0000000-0000-4000-8000-000000000002')
        self.assertEqual(r.status_code, status.HTTP_403_FORBIDDEN, r.content)
        self.assertEqual(r.json()['reason'], 'licence_exceeded')
        self.assertEqual((r.json()['seats_used'], r.json()['seats_total']), (1, 1))
        self.assertFalse(Device.objects.filter(installation_id='e0000000-0000-4000-8000-000000000002').exists())

    def test_machine_deja_enregistree_reste_acceptee_quota_plein(self):
        self._annoncer('e0000000-0000-4000-8000-000000000001')
        r = self._annoncer('e0000000-0000-4000-8000-000000000001')
        self.assertEqual(r.status_code, status.HTTP_200_OK, r.content)

    def test_temoin_ne_consomme_pas_de_siege(self):
        self._annoncer('e0000000-0000-4000-8000-000000000001')
        r = self._annoncer('e0000000-0000-4000-8000-000000000003', node_kind='temoin')
        self.assertEqual(r.status_code, status.HTTP_201_CREATED, r.content)

    def test_machine_refusee_acceptee_quand_un_siege_se_libere(self):
        self._annoncer('e0000000-0000-4000-8000-000000000001')
        self.assertEqual(self._annoncer('e0000000-0000-4000-8000-000000000002').status_code, 403)
        Device.objects.filter(installation_id='e0000000-0000-4000-8000-000000000001').update(is_active=False)
        r = self._annoncer('e0000000-0000-4000-8000-000000000002')
        self.assertEqual(r.status_code, status.HTTP_201_CREATED, r.content)

    def test_licence_reduite_refuse_les_machines_en_surnombre(self):
        self._annoncer('e0000000-0000-4000-8000-000000000001')
        Device.objects.create(tenant=self.tenant, installation_id='e0000000-0000-4000-8000-000000000004',
                              is_active=True)
        r = self._annoncer('e0000000-0000-4000-8000-000000000001')
        self.assertEqual(r.status_code, status.HTTP_403_FORBIDDEN, r.content)
        self.assertEqual((r.json()['seats_used'], r.json()['seats_total']), (2, 1))
