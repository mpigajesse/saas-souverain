"""Réglages de test du groupe D — base SQLite **jetable**.

On importe les réglages réels du projet (`config.settings`, qui lit `.env` via
python-decouple) puis on remplace la base par une base SQLite de test, créée et
détruite par le lanceur de tests Django. La base de production PostgreSQL n'est
jamais ouverte : seul le moteur SQLite est utilisé, dans un fichier jetable sous
le dossier temporaire du système (`AMANE_DTESTS_DIR` pour le changer).
"""
import os
import tempfile

from config.settings import *  # noqa: F401,F403

DOSSIER_TESTS = os.environ.get(
    'AMANE_DTESTS_DIR', os.path.join(tempfile.gettempdir(), 'amane-d-tests'))

# Base de test jetable : fichier SQLite sous DOSSIER_TESTS, recréée à chaque
# exécution. `timeout` (busy timeout) laisse les écritures concurrentes du test
# D-03 se sérialiser proprement plutôt que d'échouer en « database is locked ».
DATABASES = {
    'default': {
        'ENGINE': 'django.db.backends.sqlite3',
        'NAME': os.path.join(DOSSIER_TESTS, 'amane-d.sqlite3'),
        # IMMEDIATE : chaque transaction prend le verrou d'écriture dès son
        # début. En mode différé, deux transactions qui lisent puis écrivent
        # se bloquent mutuellement et SQLite en rejette une aussitôt
        # (« database is locked »), sans attendre `timeout`. PostgreSQL, la
        # base réelle, n'est pas concerné.
        'OPTIONS': {'timeout': 30, 'transaction_mode': 'IMMEDIATE'},
        'TEST': {'NAME': os.path.join(DOSSIER_TESTS, 'test-amane-d.sqlite3')},
    }
}

# Hachage rapide : les tests ne créent pas de mots de passe de production.
PASSWORD_HASHERS = ['django.contrib.auth.hashers.MD5PasswordHasher']