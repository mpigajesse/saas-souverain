#!/usr/bin/env python3
"""Compare les écritures acquittées pendant une charge (lignes « ACK ») à la base.

  python preuve_charge.py verifier --cible http://192.168.122.11:9001 C1a-ack.txt
  python preuve_charge.py nettoyer --cible http://192.168.122.11:9001

Le jeton est lu dans la variable d'environnement BANC_JETON. `nettoyer` ne
supprime que les contacts fictifs « banc-…@exemple.invalid » créés par charge.js."""
import argparse
import json
import os
import re
import sys
import urllib.request

ADRESSE = re.compile(r'ACK (banc-[a-z0-9-]+@exemple\.invalid)')


def api(cible, methode, chemin, corps=None):
    r = urllib.request.Request(cible.rstrip('/') + chemin, method=methode,
                               data=json.dumps(corps).encode() if corps is not None else None,
                               headers={'Authorization': 'token banc:' + os.environ['BANC_JETON'],
                                        'Content-Type': 'application/json'})
    with urllib.request.urlopen(r, timeout=300) as rep:
        return rep.read()


def presentes(cible):
    """Adresses fictives en base, par pages de 10 000."""
    vues, page = set(), 1
    while True:
        d = json.loads(api(cible, 'GET', '/api/subscribers?per_page=10000&order_by=id&order=asc&page=%d' % page))['data']
        vues.update(x['email'] for x in d['results'])
        if page * d['per_page'] >= d['total'] or not d['results']:
            return vues
        page += 1


def main():
    if hasattr(sys.stdout, 'reconfigure'):
        sys.stdout.reconfigure(encoding='utf-8')
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('action', choices=['verifier', 'nettoyer'])
    p.add_argument('--cible', required=True)
    p.add_argument('fichiers', nargs='*')
    a = p.parse_args()
    if not os.environ.get('BANC_JETON'):
        sys.exit('ERREUR : variable BANC_JETON absente')
    if a.action == 'nettoyer':
        # Supprime par identifiants : pas de requête SQL libre.
        total = 0
        while True:
            d = json.loads(api(a.cible, 'GET', '/api/subscribers?per_page=500&search=%40exemple.invalid'))['data']['results']
            ids = [x['id'] for x in d if x['email'].startswith('banc-') and x['email'].endswith('@exemple.invalid')]
            if not ids:
                break
            api(a.cible, 'DELETE', '/api/subscribers?' + '&'.join('id=%d' % i for i in ids))
            total += len(ids)
        print('%d contacts fictifs supprimés' % total)
        return
    if not a.fichiers:
        sys.exit('ERREUR : aucun fichier d\'accusés')
    ack = set()
    for f in a.fichiers:
        with open(f, encoding='utf-8', errors='replace') as h:
            ack.update(ADRESSE.findall(h.read()))
    if not ack:
        sys.exit('ERREUR : aucune écriture acquittée dans les fichiers')
    en_base = presentes(a.cible)
    perdues = sorted(ack - en_base)
    print('%d écritures acquittées, %d absentes de la base : %s' % (len(ack), len(perdues), 'FAIL' if perdues else 'PASS'))
    for x in perdues[:20]:
        print('  ' + x)
    sys.exit(1 if perdues else 0)


if __name__ == '__main__':
    main()
