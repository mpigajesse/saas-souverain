"""Réglages de test du groupe D — PostgreSQL **jetable**.

Pour les tests de concurrence (D-03) : SQLite sérialise les écritures au niveau
du fichier et masque les courses que PostgreSQL (READ COMMITTED) laisse passer.
On vise une instance de test dédiée, jamais la base du portail :

    docker run -d --rm --name amane-dtests-pg -e POSTGRES_USER=dtests \
        -e POSTGRES_PASSWORD=dtests -e POSTGRES_DB=dtests \
        -p 127.0.0.1:55432:5432 postgres:17-alpine
    AMANE_DTESTS_PG=1 python tools/run_d_tests.py D03

Les paramètres se changent par `AMANE_DTESTS_PG_{HOTE,PORT,UTILISATEUR,MOT_DE_PASSE}`.
"""
import os

from config.settings import *  # noqa: F401,F403

DATABASES = {
    'default': {
        'ENGINE': 'django.db.backends.postgresql',
        'NAME': 'dtests',
        'USER': os.environ.get('AMANE_DTESTS_PG_UTILISATEUR', 'dtests'),
        'PASSWORD': os.environ.get('AMANE_DTESTS_PG_MOT_DE_PASSE', 'dtests'),
        'HOST': os.environ.get('AMANE_DTESTS_PG_HOTE', '127.0.0.1'),
        'PORT': os.environ.get('AMANE_DTESTS_PG_PORT', '55432'),
        'TEST': {'NAME': 'test_amane_d'},
    }
}

PASSWORD_HASHERS = ['django.contrib.auth.hashers.MD5PasswordHasher']
