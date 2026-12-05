"""Écrivain de la campagne, lancé DANS le conteneur PostgreSQL d'un serveur.

Insère environ dix lignes par seconde sur le primaire et note chaque réponse
dans un fichier, vidé sur le disque avant l'écriture suivante. Une ligne notée
« ok » a été confirmée : elle doit exister à la fin de l'essai.

Ne JAMAIS borner les écritures par statement_timeout : annuler une requête qui
attend la réplique fait répondre « succès » à PostgreSQL sans réplication. Le
délai est donc tenu côté client, en fermant la connexion.

Usage : ecrivain.py <essai> <machine> <hote:port[,hote:port]> <fichier>
Mot de passe du rôle « campagne » : variable CAMPAGNE_MDP.
"""
import json
import os
import select
import sys
import time

import psycopg2
import psycopg2.extensions as ext

DELAI_S = 2.0      # réponse à une écriture
CONNEXION_S = 0.6  # court : c'est la résolution de la mesure d'interruption
PERIODE_S = 0.1
limite = 0.0


def attendre(conn):
    """Remplace l'attente bloquante de psycopg2 : lève après `limite`.

    Ne pas fermer la connexion ici : psycopg2 tient déjà son verrou, l'écrivain
    se bloquerait pour toujours. Il la ferme lui-même quand cette fonction lève.
    """
    while True:
        etat = conn.poll()
        if etat == ext.POLL_OK:
            return
        reste = limite - time.monotonic()
        if reste <= 0:
            raise TimeoutError("sans réponse")
        lit = [conn.fileno()] if etat == ext.POLL_READ else []
        ecrit = [conn.fileno()] if etat == ext.POLL_WRITE else []
        select.select(lit, ecrit, [], reste)


def main():
    global limite
    essai, machine, cibles, fichier = sys.argv[1:5]
    cibles = [c.rsplit(":", 1) for c in cibles.split(",")]
    ext.set_wait_callback(attendre)
    conn, i, n = None, 0, 0
    with open(fichier, "a", encoding="utf-8") as f:
        while True:
            debut = time.monotonic()
            n += 1
            ligne = {"id": f"{essai}/{machine}/{n}", "t": time.time(), "m": debut}
            try:
                if conn is None or conn.closed:
                    hote, port = cibles[i % len(cibles)]
                    i += 1
                    limite = time.monotonic() + CONNEXION_S
                    conn = psycopg2.connect(host=hote, port=port, user="campagne", dbname="postgres",
                                            password=os.environ["CAMPAGNE_MDP"], application_name="amane-campagne")
                    conn.autocommit = True
                limite = time.monotonic() + DELAI_S
                with conn.cursor() as c:
                    c.execute("insert into campagne(id, essai) values (%s, %s)"
                              " returning ('x' || substr(pg_walfile_name(pg_current_wal_lsn()), 1, 8))::bit(32)::int",
                              (ligne["id"], essai))
                    ligne["tl"] = c.fetchone()[0]
                ligne["ok"] = True
            except Exception as e:  # toute erreur = écriture non confirmée
                ligne["ok"], ligne["err"] = False, type(e).__name__
                try:
                    conn and conn.close()
                except Exception:
                    pass
                conn = None
            ligne["t"], ligne["m"] = time.time(), time.monotonic()
            f.write(json.dumps(ligne) + "\n")
            f.flush()
            os.fsync(f.fileno())
            time.sleep(max(0.0, PERIODE_S - (time.monotonic() - debut)))


main()
