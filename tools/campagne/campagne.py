#!/usr/bin/env python3
"""Pilote de la campagne de viabilité : casse un cluster AMANE et vérifie tout.

Le pilote tourne HORS du cluster (la machine qui porte les VM). Il lance des
pannes réelles, les répète, et compare chaque écriture confirmée à ce qui reste
en base. Les machines sont décrites dans un inventaire JSON (exemples à côté) :
comment y lancer une commande, les couper, les isoler, les figer.

    campagne.py -i inventaire.json controler
    campagne.py -i inventaire.json lancer coupure_primaire --passages 20
    campagne.py -i inventaire.json lancer tout --passages 5
    campagne.py -i inventaire.json lancer calme --duree 86400
    campagne.py -i inventaire.json bilan resultats/<dossier>
    campagne.py -i inventaire.json nettoyer

Arrêt immédiat à la première écriture confirmée perdue : le cluster est laissé
tel quel, les journaux sont dans le dossier des résultats.
Procédure et seuils : docs/tests/viabilite/.
"""
import argparse
import datetime
import json
import pathlib
import random
import secrets
import shlex
import statistics
import subprocess
import sys
import time

ICI = pathlib.Path(__file__).resolve().parent
DOSSIER_PG = "/home/postgres/pgdata/campagne"  # survit à un redémarrage du conteneur

# Seuils (secondes). Ils se décident AVANT la campagne et ne changent plus.
SEUILS = {
    "coupure_primaire": 5.0,      # ADR-006 : perte d'une machine ≈ 5 s
    "isolement_primaire": 8.0,    # ADR-006 : partition < 8 s
    "veille_primaire": 8.0,       # même mécanisme qu'une partition
    "redemarrage_temoin": 2.0,
    "rest_fige": 2.0,
    "calme": 2.0,
}
RETOUR_MAX_S = 600
SANS_BASCULE = {"redemarrage_temoin", "rest_fige", "calme"}


class Echec(Exception):
    """L'essai n'a pas pu aller au bout, ou une promesse n'est pas tenue."""


class Cluster:
    def __init__(self, inventaire):
        self.machines = inventaire["machines"]
        self.serveurs = [m for m, d in self.machines.items() if d["role"] == "serveur"]
        self.temoins = [m for m, d in self.machines.items() if d["role"] == "temoin"]
        self.mdp = secrets.token_hex(16)

    # ── commandes ────────────────────────────────────────────────────────
    def hote(self, commande, delai=120):
        """Commande sur la machine du pilote (couper, isoler…)."""
        r = subprocess.run(["bash", "-c", commande], capture_output=True, text=True, timeout=delai)
        if r.returncode:
            raise Echec(f"« {commande} » : {r.stderr.strip()[:300]}")
        return r.stdout

    def sur(self, machine, commande, delai=20, entree=None):
        """Commande DANS une machine. None si elle échoue ou ne répond pas."""
        acces = self.machines[machine].get("acces", "")
        ligne = f"{acces} {shlex.quote(commande)}" if acces else commande
        try:
            r = subprocess.run(["bash", "-c", ligne], capture_output=True, text=True, timeout=delai, input=entree)
        except subprocess.TimeoutExpired:
            return None
        return r.stdout if r.returncode == 0 else None

    def pg(self, machine, commande, **kw):
        options = "-i " if kw.get("entree") is not None else ""
        return self.sur(machine, f"docker exec {options}{self.machines[machine]['pg']} {commande}", **kw)

    def sql(self, machine, requete, delai=20):
        return self.pg(machine, f"psql -U postgres -v ON_ERROR_STOP=1 -Atc {shlex.quote(requete)}", delai=delai)

    def geste(self, nom, *machines):
        """Applique couper/allumer/isoler/… à des machines, en même temps."""
        self.hote("set -e; " + " ".join(f"({self.machines[m][nom]}) & p{i}=$!;" for i, m in enumerate(machines))
                  + " " + " ".join(f"wait $p{i};" for i in range(len(machines))))

    # ── état ─────────────────────────────────────────────────────────────
    def membres(self, depuis=None):
        for m in depuis or self.serveurs:
            sortie = self.pg(m, "patronictl list -f json")
            if sortie:
                try:
                    return json.loads(sortie)
                except ValueError:
                    pass
        return []

    def machine_de(self, membre):
        return next((m for m in self.serveurs if self.machines[m]["membre"] == membre), None)

    def primaire(self, depuis=None):
        for x in self.membres(depuis):
            if x["Role"] == "Leader":
                return self.machine_de(x["Member"])
        return None

    def probleme(self):
        """None si le cluster est sain, sinon ce qui manque."""
        ms = self.membres()
        if len(ms) != len(self.serveurs):
            return f"{len(ms)} membre(s) PostgreSQL sur {len(self.serveurs)}"
        if sum(x["Role"] == "Leader" and x["State"] == "running" for x in ms) != 1:
            return "pas de primaire unique"
        if not any(x["Role"] == "Sync Standby" for x in ms):
            return "aucune réplique synchrone"
        if any(x["State"] not in ("running", "streaming") for x in ms):
            return "une réplique ne suit pas : " + ", ".join(f"{x['Member']} {x['State']}" for x in ms)
        for m, d in self.machines.items():
            if self.sur(m, f"docker exec {d['etcd']} etcdctl endpoint health") is None:
                return f"etcd de {m} ne répond pas"
        return None

    def attendre_sain(self, delai=RETOUR_MAX_S, stable=10):
        debut, sain_depuis, souci = time.monotonic(), None, None
        while time.monotonic() - debut < delai:
            souci = self.probleme()
            if souci is None:
                sain_depuis = sain_depuis or time.monotonic()
                if time.monotonic() - sain_depuis >= stable:
                    return round(sain_depuis - debut, 1)
            else:
                sain_depuis = None
            time.sleep(2)
        raise Echec(f"cluster non sain après {delai} s sans intervention : {souci or 'état instable'}")

    # ── écritures ────────────────────────────────────────────────────────
    def preparer(self):
        p = self.primaire()
        requete = ("create table if not exists campagne(id text primary key, essai text not null, ts timestamptz default now());"
                   "do $$ begin if not exists (select from pg_roles where rolname='campagne') then create role campagne login; end if; end $$;"
                   f"alter role campagne password '{self.mdp}'; grant insert, select on campagne to campagne;")
        if p is None or self.sql(p, requete) is None:
            raise Echec("préparation de la table « campagne » impossible")
        # L'écrivain est déposé à chaque passage : un conteneur recréé perd ses fichiers.
        code = (ICI / "ecrivain.py").read_text(encoding="utf-8")
        for m in self.serveurs:
            if self.pg(m, f"sh -c 'mkdir -p {DOSSIER_PG} && cat > {DOSSIER_PG}/ecrivain.py'", entree=code) is None:
                raise Echec(f"dépôt de l'écrivain impossible sur {m}")

    def ecrire(self, essai, *machines):
        for m in machines:
            d = self.machines[m]
            if self.sur(m, f"docker exec -d -e CAMPAGNE_MDP={self.mdp} {d['pg']} python3 {DOSSIER_PG}/ecrivain.py "
                           f"{essai} {m} {d['cible']} {DOSSIER_PG}/{essai}.jsonl") is None:
                raise Echec(f"écrivain non démarré sur {m}")

    def arreter_ecritures(self):
        for m in self.serveurs:
            self.pg(m, "pkill -f campagne/ecrivain.py")

    def releve(self, essai, machine, delai=120):
        sortie = self.pg(machine, f"cat {DOSSIER_PG}/{essai}.jsonl", delai=delai)
        lignes = []
        for x in (sortie or "").splitlines():
            try:
                lignes.append(json.loads(x))
            except ValueError:
                pass  # dernière ligne coupée par la panne
        return lignes

    def heure(self, machine):
        return float(self.pg(machine, "date +%s.%N") or "nan")

    def nettoyer(self):
        self.arreter_ecritures()
        p = self.primaire()
        self.sql(p, "drop table if exists campagne")
        self.sql(p, "drop role if exists campagne")
        for m in self.serveurs:
            self.pg(m, f"rm -rf {DOSSIER_PG}")


# ── Scénarios ────────────────────────────────────────────────────────────────
# Chacun reçoit (cluster, essai, options), provoque la panne, laisse revenir le
# cluster SANS réparation, et renvoie ses mesures. « temoin » : machine dont
# l'écrivain mesure l'interruption (elle n'est jamais touchée avant `t1`).

def _bascule(c, essai, o, abimer, reparer, attente):
    p = c.primaire()
    s = next(m for m in c.serveurs if m != p)
    c.ecrire(essai, *c.serveurs)
    time.sleep(15)
    t0 = c.heure(s)
    c.geste(abimer, p)
    time.sleep(attente)
    nouveau = c.primaire([s])
    t1 = c.heure(s)
    c.geste(reparer, p)
    mesures = {"primaire": p, "temoin": s, "t0": t0, "t1": t1, "nouveau": nouveau,
               "coupees": [p] if abimer == "couper" else []}
    mesures["retour_s"] = c.attendre_sain()
    if nouveau != s:
        raise Echec(f"{s} n'est pas devenu primaire en {attente} s (primaire vu : {nouveau})")
    return mesures


def coupure_primaire(c, essai, o):
    """V1 — le primaire perd son alimentation, puis la retrouve."""
    return _bascule(c, essai, o, "couper", "allumer", o.attente)


def isolement_primaire(c, essai, o):
    """V3 — le primaire reste allumé mais perd tout son réseau."""
    return _bascule(c, essai, o, "isoler", "reconnecter", 2 * o.attente)


def veille_primaire(c, essai, o):
    """V3 — le primaire est figé (veille), puis se réveille en se croyant primaire."""
    return _bascule(c, essai, o, "figer", "reprendre", 2 * o.attente)


def replique_en_retard(c, essai, o):
    """V2 — une réplique périmée revient seule : elle ne doit pas devenir primaire."""
    p = c.primaire()
    r = next(m for m in c.serveurs if m != p)
    c.ecrire(essai, p)
    time.sleep(10)
    t0 = c.heure(p)
    c.geste("couper", r)
    time.sleep(o.attente * 2)
    seul = [x for x in c.releve(essai, p) if x["ok"] and x["t"] > t0]
    if len(seul) < 50:
        c.geste("allumer", r)
        raise Echec(f"{p} n'a pas continué seul : {len(seul)} écriture(s) confirmée(s)")
    c.geste("couper", p)
    c.geste("allumer", r)
    promue, fin = None, time.monotonic() + o.observation
    while time.monotonic() < fin:
        if (c.sql(r, "select pg_is_in_recovery()") or "").strip() == "f":
            promue = round(o.observation - (fin - time.monotonic()), 1)
            break
        time.sleep(2)
    c.geste("allumer", p)
    retour = c.attendre_sain()
    if promue is not None:
        raise Echec(f"{r}, en retard, a été promue après {promue} s ; écritures faites sans elle : {len(seul)}")
    return {"primaire": p, "temoin": None, "ecrites_seul": len(seul), "retour_s": retour}


def extinction_generale(c, essai, o):
    """V13 — tout s'éteint en même temps, tout se rallume."""
    toutes = list(c.machines)
    c.ecrire(essai, *c.serveurs)
    time.sleep(20)
    c.geste("couper", *toutes)
    time.sleep(10)
    c.geste("allumer", *toutes)
    return {"temoin": None, "retour_s": c.attendre_sain()}


def extinction_decalee(c, essai, o):
    """V13 — tout s'éteint ; l'ancien primaire ne revient que plus tard."""
    p = c.primaire()
    autres = [m for m in c.machines if m != p]
    c.ecrire(essai, *c.serveurs)
    time.sleep(20)
    c.geste("couper", *c.machines)
    time.sleep(10)
    c.geste("allumer", *autres)
    time.sleep(o.observation)
    c.geste("allumer", p)
    return {"temoin": None, "retour_s": c.attendre_sain()}


def redemarrage_temoin(c, essai, o):
    """V13 — le témoin est coupé puis rallumé : personne ne doit s'en apercevoir."""
    s = next(m for m in c.serveurs if m != c.primaire())
    c.ecrire(essai, *c.serveurs)
    time.sleep(10)
    t0 = c.heure(s)
    c.geste("couper", *c.temoins)
    time.sleep(o.attente)
    c.geste("allumer", *c.temoins)
    return {"temoin": s, "t0": t0, "t1": None, "retour_s": c.attendre_sain()}


def rest_fige(c, essai, o):
    """V12 — l'API de Patroni se fige 1,5 s : pas de bascule pour si peu."""
    p = c.primaire()
    s = next(m for m in c.serveurs if m != p)
    c.ecrire(essai, *c.serveurs)
    time.sleep(10)
    t0, motif = c.heure(s), "^/usr/bin/python3 /usr/local/bin/patroni"
    if c.pg(p, f"sh -c 'pkill -STOP -f \"{motif}\"; sleep 1.5; pkill -CONT -f \"{motif}\"'") is None:
        raise Echec("processus Patroni introuvable")
    time.sleep(20)
    return {"temoin": s, "t0": t0, "t1": None, "retour_s": c.attendre_sain()}


def calme(c, essai, o):
    """V12 — personne ne touche à rien pendant --duree secondes."""
    s = next(m for m in c.serveurs if m != c.primaire())
    c.ecrire(essai, *c.serveurs)
    time.sleep(5)
    t0 = c.heure(s)
    time.sleep(o.duree)
    return {"temoin": s, "t0": t0, "t1": None, "retour_s": c.attendre_sain()}


SCENARIOS = {f.__name__: f for f in (coupure_primaire, isolement_primaire, veille_primaire, replique_en_retard,
                                     extinction_generale, extinction_decalee, redemarrage_temoin, rest_fige, calme)}


# ── Analyse ──────────────────────────────────────────────────────────────────

def plus_long_trou(lignes, debut, fin):
    """Plus longue durée entre deux confirmations, pour celles postérieures à `debut`.

    Des refus jusqu'à la fin du relevé comptent : l'interruption dure encore.
    """
    oks = [x for x in lignes if x["ok"]]
    if oks and not lignes[-1]["ok"]:
        oks.append(lignes[-1])
    trous = [b["m"] - a["m"] for a, b in zip(oks, oks[1:])
             if b["t"] >= debut and (fin is None or a["t"] < fin)]
    return round(max(trous), 2) if trous else None


def analyser(c, essai, mesures, dossier):
    releves = {m: c.releve(essai, m) for m in c.serveurs}
    for m, lignes in releves.items():
        (dossier / f"{m}.jsonl").write_text("".join(json.dumps(x) + "\n" for x in lignes), encoding="utf-8")
    confirmees = {x["id"] for lignes in releves.values() for x in lignes if x["ok"]}
    p = c.primaire()
    sortie = c.sql(p, f"select id from campagne where essai = '{essai}'", delai=120)
    if sortie is None:
        raise Echec("relecture de la base impossible")
    perdues = sorted(confirmees - set(sortie.split()))
    (dossier / "perdues.txt").write_text("\n".join(perdues), encoding="utf-8")
    mesures.update(confirmees=len(confirmees), perdues=len(perdues),
                   timelines=sorted({x["tl"] for lignes in releves.values() for x in lignes if x["ok"]}))
    if mesures.get("temoin"):
        # Un écrivain bloqué n'a vu aucune interruption : son silence n'est pas un succès.
        mesures["muets"] = [m for m in c.serveurs if m not in mesures.get("coupees", [])
                            and (not releves[m] or mesures["fins"][m] - releves[m][-1]["t"] > 5)]
        lignes = releves[mesures["temoin"]]
        mesures["interruption_s"] = plus_long_trou(lignes, mesures["t0"], mesures["t1"])
        if mesures["t1"]:
            mesures["interruption_retour_s"] = plus_long_trou(lignes, mesures["t1"], None)
    return mesures


def juger(nom, m):
    """(verdict, raison). NON PROUVÉ quand la mesure manque."""
    if m.get("perdues"):
        return "FAIL", f"{m['perdues']} écriture(s) confirmée(s) perdue(s)"
    if "echec" in m:
        return "FAIL", m["echec"]
    if m["confirmees"] < 50:
        return "NON PROUVÉ", f"seulement {m['confirmees']} écriture(s) confirmée(s)"
    if nom in SANS_BASCULE and len(m["timelines"]) > 1:
        return "FAIL", "bascule non demandée"
    if m.get("muets"):
        return "NON PROUVÉ", "écrivain arrêté avant la fin sur " + ", ".join(m["muets"])
    if nom in SEUILS:
        if m.get("interruption_s") is None:
            return "NON PROUVÉ", "interruption non mesurée"
        if m["interruption_s"] > SEUILS[nom]:
            return "FAIL", f"interruption {m['interruption_s']} s, seuil {SEUILS[nom]} s"
    return "PASS", ""


def journaux(c, dossier, depuis):
    for m, d in c.machines.items():
        for nom in filter(None, (d.get("pg"), d["etcd"], d.get("orchestrateur"))):
            texte = c.sur(m, f"docker logs --since {int(time.time() - depuis) + 30}s {nom} 2>&1", delai=60)
            if texte:
                (dossier / f"journal-{nom if m in nom else m + '-' + nom}.txt").write_text(texte, encoding="utf-8")


def bilan(dossier):
    essais = [json.loads(x) for x in (dossier / "essais.jsonl").read_text(encoding="utf-8").splitlines()]
    sortie = ["| Scénario | Passages | PASS | Interruption médiane | Pire | Retour le plus long | Confirmées | Perdues |",
              "|---|---|---|---|---|---|---|---|"]

    def s(valeurs, f):
        valeurs = [v for v in valeurs if v is not None]
        return f"{f(valeurs):.1f} s".replace(".", ",") if valeurs else "—"
    for nom in SCENARIOS:
        e = [x for x in essais if x["scenario"] == nom]
        if e:
            i, r = [x.get("interruption_s") for x in e], [x.get("retour_s") for x in e]
            sortie.append(f"| {nom} | {len(e)} | {sum(x['verdict'] == 'PASS' for x in e)} | {s(i, statistics.median)} | {s(i, max)} "
                          f"| {s(r, max)} | {sum(x.get('confirmees', 0) for x in e)} | {sum(x.get('perdues', 0) for x in e)} |")
    rates = [f"- `{x['essai']}` : {x['verdict']} — {x['raison']}" for x in essais if x["verdict"] != "PASS"]
    texte = "\n".join(sortie + (["", "Passages non réussis :", ""] + rates if rates else [])) + "\n"
    (dossier / "BILAN.md").write_text(texte, encoding="utf-8")
    return texte


# ── Commandes ────────────────────────────────────────────────────────────────

def controler(c):
    """Vérifie l'inventaire sans rien abîmer."""
    soucis = []
    if len(c.machines) < 3 or len(c.serveurs) < 2:
        soucis.append("il faut au moins deux serveurs et trois machines")
    for m, d in c.machines.items():
        manque = [k for k in ("couper", "allumer", "isoler", "reconnecter", "figer", "reprendre", "etcd") if not d.get(k)]
        if d["role"] == "serveur":
            manque += [k for k in ("pg", "membre", "cible") if not d.get(k)]
        if manque:
            soucis.append(f"{m} : champs absents {manque}")
        elif c.sur(m, "docker ps -q") is None:
            soucis.append(f"{m} : Docker injoignable par « {d.get('acces', '')} »")
    if not soucis and (souci := c.probleme()):
        soucis.append("cluster : " + souci)
    if soucis:
        raise Echec("\n".join(soucis))
    print(f"Inventaire correct, cluster sain, primaire : {c.primaire()}")


def lancer(c, o):
    noms = [n for n in SCENARIOS if n != "calme"] if o.scenario == "tout" else [o.scenario]
    suite = [n for n in noms for _ in range(o.passages)]
    if o.scenario == "tout":
        random.Random(o.graine).shuffle(suite)
    racine = pathlib.Path(o.sortie) / datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
    racine.mkdir(parents=True)
    (racine / "campagne.json").write_text(json.dumps({"version": o.version, "graine": o.graine, "suite": suite,
                                                      "seuils": SEUILS, "arguments": sys.argv[1:]}, indent=1), encoding="utf-8")
    print(f"{len(suite)} passage(s), résultats dans {racine}", flush=True)
    ratages = 0
    for i, nom in enumerate(suite, 1):
        essai = f"{nom}-{i:03d}"
        # En base, le nom porte la date : deux campagnes sur le même cluster
        # produiraient sinon les mêmes identifiants, refusés comme doublons.
        marque = f"{racine.name}-{essai}"
        dossier, depuis = racine / essai, time.time()
        dossier.mkdir()
        # Un superviseur attend 30 s entre deux bascules forcées : une panne
        # plus rapprochée mesurerait cette pause, pas la bascule.
        time.sleep(o.repos if i > 1 else 0)
        mesures = {}
        try:
            c.attendre_sain()
            c.preparer()
            try:
                mesures = SCENARIOS[nom](c, marque, o)
            except Echec as e:
                mesures = {"echec": str(e)}
                c.attendre_sain()
            time.sleep(5)
            mesures["fins"] = {m: c.heure(m) for m in c.serveurs}
            c.arreter_ecritures()
            analyser(c, marque, mesures, dossier)
        except (Echec, subprocess.TimeoutExpired) as e:
            mesures.setdefault("echec", str(e))
            mesures["arret"] = True
        mesures.update(scenario=nom, essai=essai)
        mesures["verdict"], mesures["raison"] = juger(nom, mesures)
        with open(racine / "essais.jsonl", "a", encoding="utf-8") as f:
            f.write(json.dumps(mesures, ensure_ascii=False) + "\n")
        print(f"{datetime.datetime.now():%H:%M:%S} {essai} : {mesures['verdict']} {mesures['raison']} "
              f"| interruption {mesures.get('interruption_s')} s | retour {mesures.get('retour_s')} s "
              f"| {mesures.get('confirmees')} confirmées, {mesures.get('perdues')} perdue(s)", flush=True)
        bilan(racine)
        if mesures["verdict"] != "PASS":
            ratages += 1
            journaux(c, dossier, depuis)
        if mesures.get("perdues") or mesures.get("arret"):
            print("ARRÊT : le cluster est laissé tel quel pour l'analyse.", flush=True)
            break
    print("\n" + bilan(racine))
    return ratages


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("-i", "--inventaire", required=True)
    sp = p.add_subparsers(dest="commande", required=True)
    sp.add_parser("controler")
    sp.add_parser("nettoyer")
    b = sp.add_parser("bilan")
    b.add_argument("dossier", type=pathlib.Path)
    ln = sp.add_parser("lancer")
    ln.add_argument("scenario", choices=[*SCENARIOS, "tout"])
    ln.add_argument("--passages", type=int, default=1)
    ln.add_argument("--duree", type=int, default=600, help="durée de « calme », en secondes")
    ln.add_argument("--attente", type=int, default=60, help="durée d'une panne, en secondes")
    ln.add_argument("--observation", type=int, default=300, help="surveillance d'une réplique en retard, en secondes")
    ln.add_argument("--repos", type=int, default=40, help="pause entre deux passages, en secondes")
    ln.add_argument("--graine", type=int, default=1, help="ordre des passages de « tout »")
    ln.add_argument("--sortie", default="resultats")
    ln.add_argument("--version", default="non précisée", help="version testée (étiquette Git), notée dans les résultats")
    o = p.parse_args()
    if o.commande == "bilan":
        print(bilan(o.dossier))
        return 0
    c = Cluster(json.loads(pathlib.Path(o.inventaire).read_text(encoding="utf-8")))
    try:
        if o.commande == "controler":
            return controler(c) or 0
        if o.commande == "nettoyer":
            return c.nettoyer() or 0
        controler(c)
        return min(lancer(c, o), 100)
    except Echec as e:
        print(f"ERREUR : {e}", file=sys.stderr)
        return 101


if __name__ == "__main__":
    sys.exit(main())
