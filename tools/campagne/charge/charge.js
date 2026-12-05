// Charge du banc AMANE (k6). Un seul script, un essai par code.
//
//   C0 jeu de départ       C1 usage normal         C2 utilisateurs simultanés
//   C3 point de rupture    C4 pic brutal           C5 gros envois
//   C7 endurance           C8 charge de fond pendant une panne
//   C9 application gelée   (C6, connexions saturées : pas écrit)
//
// Variables (-e NOM=valeur, jeton par variable d'environnement seulement) :
//   ESSAI  code de passage, ex. C1a (le test est déduit des deux premiers caractères)
//   CIBLE  adresse du serveur visé, ex. http://192.168.122.11:9001
//   BANC_JETON  jeton de l'utilisateur d'API « banc » de listmonk
//   DUREE  remplace la durée d'un palier (répétition), ex. 30s
//
// Lectures : fiches de contacts (90 %) et listes. Écritures : ajout d'un contact
// fictif (domaine .invalid, aucun courriel). La PAGE de contacts est exclue : à
// une centaine de demandes simultanées, listmonk 6.2.0 se bloque pour de bon (ses
// 25 connexions attendent une 26e) : c'est l'essai C9. Chaque écriture acquittée est
// imprimée « ACK <adresse> » : preuve_charge.py les compare à la base.
import http from 'k6/http';
import { check, sleep } from 'k6';
import { Counter, Rate, Trend } from 'k6/metrics';

const ESSAI = __ENV.ESSAI || '';
const TEST = ESSAI.slice(0, 2);
const CIBLE = (__ENV.CIBLE || '').replace(/\/$/, '');
const D = (defaut) => __ENV.DUREE || defaut;
if (!/^C[0-9][a-z0-9]*$/i.test(ESSAI) || !CIBLE || !__ENV.BANC_JETON) {
  throw new Error('ESSAI, CIBLE et BANC_JETON sont obligatoires');
}
const ENTETES = { Authorization: `token banc:${__ENV.BANC_JETON}`, 'Content-Type': 'application/json' };
const DEPART = 10000; // contacts créés par C0

const lecture = new Trend('lecture_ms', true);
const ecriture = new Trend('ecriture_ms', true);
const erreurs = new Rate('erreurs');
const acquittees = new Counter('ecritures_acquittees');
const retour = new Trend('retour_ms', true); // trafic léger après la surcharge
const retourErreurs = new Rate('retour_erreurs');

const debit = (cible, duree, vus) => ({
  executor: 'constant-arrival-rate', exec: 'utilisateur', rate: cible, timeUnit: '1s',
  duration: duree, preAllocatedVUs: Math.min(vus, 200), maxVUs: vus,
});
const palier = (n, debut, duree) => ({
  executor: 'constant-vus', exec: 'humain', vus: n, duration: `${duree}s`, startTime: `${debut}s`,
  gracefulStop: '0s', tags: { palier: String(n) },
});
const secondes = (t) => { const m = /^(\d+)(s|m|h)$/.exec(t); return m[1] * { s: 1, m: 60, h: 3600 }[m[2]]; };
// Après une surcharge : 60 s pour récupérer, puis 2 min de trafic léger jugées.
const apres = (debut) => ({
  executor: 'constant-arrival-rate', exec: 'leger', rate: 10, timeUnit: '1s', duration: D('2m'),
  startTime: `${debut + 60}s`, preAllocatedVUs: 20, maxVUs: 50,
});
const RETOUR_NORMAL = { retour_erreurs: ['rate<0.01'], retour_ms: ['p(95)<1000'] };

function scenarios() {
  switch (TEST) {
    case 'C0': return [{ depart: { executor: 'shared-iterations', exec: 'ajout', vus: 20, iterations: Number(__ENV.CONTACTS || DEPART), maxDuration: '30m' } },
      { erreurs: ['rate==0'] }];
    case 'C1': return [{ normal: debit(100, D('10m'), 400) },
      { erreurs: ['rate<0.01'], lecture_ms: ['p(95)<300'], ecriture_ms: ['p(95)<1000'], dropped_iterations: ['count==0'] }];
    case 'C2': {
      const d = secondes(D('5m')), s = {}, seuils = {};
      [50, 100, 200, 500].forEach((n, i) => {
        s[`simultanes_${n}`] = palier(n, i * d, d);
        // Au-delà de 100 : seuils toujours vrais, pour que k6 imprime le détail du palier.
        seuils[`erreurs{palier:${n}}`] = [n <= 100 ? 'rate<0.01' : 'rate<=1'];
        seuils[`lecture_ms{palier:${n}}`] = [n <= 100 ? 'p(95)<1000' : 'p(95)>=0'];
        seuils[`ecriture_ms{palier:${n}}`] = [n <= 100 ? 'p(95)<2000' : 'p(95)>=0'];
      });
      return [s, seuils];
    }
    case 'C3': { // montée continue ; s'arrête seule à 5 % d'erreurs ou p95 > 5 s
      const d = secondes(D('2m')), paliers = [100, 200, 400, 800, 1200, 1600];
      return [{
        rupture: { executor: 'ramping-vus', exec: 'utilisateur', startVUs: 0, gracefulRampDown: '0s',
          stages: paliers.map((n) => ({ target: n, duration: `${d}s` })) },
      }, { erreurs: [{ threshold: 'rate<0.05', abortOnFail: true, delayAbortEval: '30s' }],
        lecture_ms: [{ threshold: 'p(95)<5000', abortOnFail: true, delayAbortEval: '30s' }] }];
    }
    case 'C4': return [{
      pic: { executor: 'ramping-vus', exec: 'utilisateur', startVUs: 10, gracefulRampDown: '0s',
        stages: [{ target: 10, duration: '30s' }, { target: 500, duration: '10s' }, { target: 500, duration: '1m' }, { target: 0, duration: '1s' }] },
      retour: apres(101) }, RETOUR_NORMAL];
    case 'C5': return [{
      envois: { executor: 'per-vu-iterations', exec: 'grosEnvoi', vus: 20, iterations: 3, maxDuration: '10m' },
      // Pendant les envois, un utilisateur ordinaire doit encore être servi.
      pendant: { executor: 'constant-arrival-rate', exec: 'leger', rate: 5, timeUnit: '1s', duration: D('3m'), preAllocatedVUs: 20, maxVUs: 100 } },
    { retour_erreurs: ['rate<0.01'], retour_ms: ['p(95)<3000'] }];
    case 'C7': return [{ endurance: debit(50, D('8h'), 200) },
      { erreurs: ['rate<0.001'], lecture_ms: ['p(95)<300'], ecriture_ms: ['p(95)<1000'] }];
    case 'C9': return [{ gel: { executor: 'constant-vus', exec: 'pageContacts', vus: 100, duration: D('30s') } }, {}]; // jugé à la main
    case 'C8': return [{ fond: debit(100, D('10m'), 1000) }, {}]; // jugé par la sonde et preuve_charge.py
  }
  throw new Error(`pas de charge k6 pour ${TEST}`);
}
const [sc, seuils] = scenarios();
export const options = {
  scenarios: sc, thresholds: seuils, discardResponseBodies: true, noConnectionReuse: false,
  summaryTrendStats: ['med', 'p(95)', 'p(99)', 'max'], userAgent: 'banc-amane',
};

const P = (extra) => Object.assign({ headers: ENTETES, timeout: '30s' }, extra);

export function ajout() {
  const adresse = `banc-${ESSAI}-${__VU}-${__ITER}-${Date.now()}@exemple.invalid`.toLowerCase();
  const r = http.post(`${CIBLE}/api/subscribers`,
    JSON.stringify({ email: adresse, name: `Contact ${ESSAI}`, status: 'enabled', lists: [] }), P());
  ecriture.add(r.timings.duration);
  erreurs.add(r.status !== 200);
  if (r.status === 200) { acquittees.add(1); console.log(`ACK ${adresse}`); }
  return r;
}

// Identifiants du jeu de départ, lus une fois avant la charge.
export function setup() {
  if (TEST === 'C0') return { ids: [] };
  const r = http.get(`${CIBLE}/api/subscribers?per_page=10000&order_by=id&order=asc`, P({ responseType: 'text', timeout: '120s' }));
  if (r.status !== 200) throw new Error(`l'application ne répond pas (code ${r.status})`);
  const ids = r.json('data.results').map((x) => x.id);
  if (ids.length < 1000) throw new Error('moins de 1 000 contacts : lancer C0 avant');
  return { ids };
}

function lire(d, tendance, taux) {
  const chemin = Math.random() < 0.9 ? `/api/subscribers/${d.ids[Math.floor(Math.random() * d.ids.length)]}` : '/api/lists?per_page=50';
  const r = http.get(CIBLE + chemin, P());
  tendance.add(r.timings.duration);
  taux.add(r.status !== 200);
  check(r, { 'lecture 200': (x) => x.status === 200 });
}

// 80 % lectures, 20 % écritures, sans pause : débit imposé par le scénario.
export function utilisateur(d) { if (Math.random() < 0.2) ajout(); else lire(d, lecture, erreurs); }
// La même chose avec 1 à 3 s de réflexion entre deux clics : une vraie personne.
export function humain(d) { utilisateur(d); sleep(1 + Math.random() * 2); }
export function leger(d) { lire(d, retour, retourErreurs); }
export function pageContacts() { http.get(`${CIBLE}/api/subscribers?per_page=20&page=3`, P({ timeout: '5s' })); }

let gros;
export function grosEnvoi() {
  // 50 Mo vers une adresse que l'application refuse : ss-node reçoit tout avant
  // de transmettre, et rien n'est enregistré.
  if (!gros) gros = new Uint8Array(50 * 1024 * 1024).buffer;
  const r = http.post(`${CIBLE}/health`, gros, { headers: { 'Content-Type': 'application/octet-stream' }, timeout: '300s' });
  check(r, { 'envoi traité sans coupure (réponse < 500)': (x) => x.status > 0 && x.status < 500 });
}
