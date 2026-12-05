"""Le pilote juge toute la campagne : ses verdicts sont testés ici.

    python3 -m unittest discover -s tools/campagne
"""
import pathlib
import tempfile
import unittest

import campagne


def lignes(machine, *periodes, tl=1):
    """Relevé à 10 écritures par seconde. periodes : (début, fin, confirmées)."""
    return [{"id": f"e/{machine}/{i}", "t": i / 10, "m": i / 10, "tl": tl, "ok": ok}
            for debut, fin, ok in periodes for i in range(debut * 10, fin * 10)]


class FauxCluster:
    serveurs = ["m1", "m2"]

    def __init__(self, releves, absentes=()):
        self.releves, self.absentes = releves, set(absentes)

    def releve(self, essai, machine):
        return self.releves[machine]

    def primaire(self):
        return "m2"

    def sql(self, machine, requete, delai=0):
        return "\n".join(x["id"] for r in self.releves.values() for x in r if x["ok"] and x["id"] not in self.absentes)


class Jugement(unittest.TestCase):
    def verdict(self, nom, m1, m2, absentes=(), **mesures):
        base = {"temoin": "m2", "t0": 15.0, "t1": 60.0, "fins": {"m1": 80.0, "m2": 80.0}, **mesures}
        with tempfile.TemporaryDirectory() as d:
            m = campagne.analyser(FauxCluster({"m1": m1, "m2": m2}, absentes), "e", base, pathlib.Path(d))
        return campagne.juger(nom, m)[0], m

    def test_interruption_sous_puis_au_dessus_du_seuil(self):
        for fin, attendu in ((19, "PASS"), (30, "FAIL")):
            r = lignes("m2", (0, 15, True), (15, fin, False), (fin, 80, True))
            self.assertEqual(self.verdict("isolement_primaire", lignes("m1", (0, 80, True)), r)[0], attendu)

    def test_ecrivain_bloque_n_est_pas_un_succes(self):
        bloque = lignes("m2", (0, 16, True))
        self.assertEqual(self.verdict("isolement_primaire", lignes("m1", (0, 80, True)), bloque)[0], "NON PROUVÉ")

    def test_ecrivain_de_la_machine_coupee_ignore(self):
        coupee, r = lignes("m1", (0, 15, True)), lignes("m2", (0, 80, True))
        self.assertEqual(self.verdict("coupure_primaire", coupee, r, coupees=["m1"])[0], "PASS")
        self.assertEqual(self.verdict("isolement_primaire", coupee, r)[0], "NON PROUVÉ")

    def test_refus_jusqu_a_la_fin(self):
        r = lignes("m2", (0, 15, True), (15, 80, False))
        verdict, m = self.verdict("isolement_primaire", lignes("m1", (0, 80, True)), r)
        self.assertEqual(verdict, "FAIL")
        self.assertGreater(m["interruption_s"], 60)

    def test_ecriture_confirmee_perdue(self):
        r = lignes("m2", (0, 80, True))
        verdict, m = self.verdict("calme", lignes("m1", (0, 80, True)), r, absentes=["e/m2/42"], t1=None)
        self.assertEqual((verdict, m["perdues"]), ("FAIL", 1))

    def test_bascule_non_demandee(self):
        r = lignes("m2", (0, 40, True)) + lignes("m2", (40, 80, True), tl=2)
        self.assertEqual(self.verdict("rest_fige", lignes("m1", (0, 80, True)), r, t1=None)[0], "FAIL")


if __name__ == "__main__":
    unittest.main()
