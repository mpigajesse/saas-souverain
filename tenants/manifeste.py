"""Manifeste d'une application externe hébergée par AMANE (refonte V3,
ADR-002, ADR-007).

Le manifeste décrit, sans rien modifier à l'application, ce dont AMANE a besoin
pour l'exécuter :

    {
      "type_artefact": "docker",                       # binaire / exe : plus tard (ADR-002)
      "image": "editeurs/facturation@sha256:<64 hex>", # épinglée par digest
      "commande": ["/app/serveur", "--port", "8080"],  # commande d'origine de l'image
      "port": 8080,                                    # port de son interface web
      "sante": "/sante",                               # chemin sondé par le nœud
      "variables": {"APP_ENV": "production"},
      "base_de_donnees": {                             # facultatif
        "variables": {"DATABASE_URL": "postgres://{utilisateur}:{mot_de_passe}@{hote}:{port}/{base}"}
      },
      "volumes": [{"nom": "fichiers", "chemin": "/data"}]
    }

`valider()` refuse tout manifeste incomplet ou dangereux ; `pour_compose()`
le met en forme pour le gabarit de la pile (valeurs YAML sûres, `$` échappé
pour Docker Compose).
"""
import json
import re

TYPES_PRIS_EN_CHARGE = ('docker',)
TYPES_PREVUS = ('binaire', 'exe')  # ADR-002 : formats acceptés plus tard

_IMAGE = re.compile(r'^[a-z0-9][a-z0-9._/-]*@sha256:[0-9a-f]{64}$')
_VARIABLE = re.compile(r'^[A-Za-z_][A-Za-z0-9_]{0,63}$')
_VOLUME = re.compile(r'^[a-z0-9][a-z0-9-]{0,39}$')
_CHEMIN = re.compile(r'^/[A-Za-z0-9._/-]*$')
_ESPACES_RESERVES = {'utilisateur', 'mot_de_passe', 'hote', 'port', 'base'}
_ESPACE_RESERVE = re.compile(r'\{([a-z_]+)\}')

# Emplacements interdits aux volumes de l'application (D-05). Les volumes sont
# des volumes Docker NOMMÉS, jamais des chemins de l'hôte : un volume sur
# `/var/run/docker.sock` ne donne donc pas le socket de l'hôte. Ces chemins
# sont refusés en défense en profondeur : ils masqueraient le système de
# l'image (`/etc`, `/usr`…), ne peuvent pas être montés (`/proc`, `/sys`), ou
# recouvriraient les montages d'AMANE (`/amane/bin` : le lanceur ;
# `/amane/secrets-application` : les identifiants de la base).
_CHEMINS_RESERVES = (
    '/amane', '/bin', '/boot', '/dev', '/etc', '/lib', '/lib32', '/lib64', '/libx32',
    '/proc', '/root', '/run', '/sbin', '/sys', '/usr', '/var/run', '/var/lib/docker',
)
# Schéma des URL de connexion fournies par AMANE à l'application : une base
# PostgreSQL, rien d'autre (pas de `file://`, `gopher://`, `http://`…).
_SCHEMA_BASE = re.compile(r'^(jdbc:)?postgres(ql)?(\+[a-z0-9_]+)?$')


class ManifesteInvalide(ValueError):
    """Le manifeste ne peut pas être hébergé tel quel."""


def _chemin_volume(chemin) -> str:
    """Chemin absolu, normalisé, hors des emplacements réservés."""
    if not isinstance(chemin, str) or not _CHEMIN.match(chemin) or chemin == '/':
        raise ManifesteInvalide('volumes : {"nom": minuscules-et-tirets, "chemin": chemin absolu}')
    if any(segment in ('', '.', '..') for segment in chemin.split('/')[1:]):
        raise ManifesteInvalide(f'volumes : chemin non normalisé « {chemin} » (pas de //, /./, /../ ni / final)')
    for reserve in _CHEMINS_RESERVES:
        if chemin == reserve or chemin.startswith(reserve + '/'):
            raise ManifesteInvalide(f"volumes : « {chemin} » est réservé (système de l'image ou AMANE)")
    return chemin


def _variables(valeur, chemin: str) -> dict:
    if valeur is None:
        return {}
    if not isinstance(valeur, dict):
        raise ManifesteInvalide(f'{chemin} doit être un objet')
    for nom, contenu in valeur.items():
        if not _VARIABLE.match(nom) or nom.startswith('AMANE_'):
            raise ManifesteInvalide(f'{chemin} : nom de variable refusé « {nom} » (alphanumérique/_, AMANE_ réservé)')
        if not isinstance(contenu, str) or '\n' in contenu:
            raise ManifesteInvalide(f'{chemin}.{nom} doit être une chaîne sur une ligne')
    return dict(valeur)


def _commande_liste(valeur, chemin: str) -> list:
    """Une commande : liste non vide de chaînes, une ligne chacune."""
    if (not isinstance(valeur, list) or not valeur
            or not all(isinstance(c, str) and c and '\n' not in c for c in valeur)):
        raise ManifesteInvalide(f'{chemin} : liste non vide de chaînes (commande à une ligne)')
    return list(valeur)


def _hooks(valeur, chemin: str = 'hooks') -> dict:
    """Valide `hooks` : uniquement `pre_start`, une liste de commandes que le
    lanceur exécute avant le démarrage de l'application (migrations, init…).
    Rejet strict de toute clé inconnue pour éviter toute injection."""
    if valeur is None:
        return {}
    if not isinstance(valeur, dict):
        raise ManifesteInvalide(f'{chemin} doit être un objet')
    inconnus = set(valeur) - {'pre_start'}
    if inconnus:
        raise ManifesteInvalide(f'{chemin} : clés inconnues {sorted(inconnus)} (seulement pre_start)')
    pre = valeur.get('pre_start')
    if pre is None:
        return {}
    if not isinstance(pre, list) or not pre:
        raise ManifesteInvalide(f'{chemin}.pre_start : liste non vide de commandes')
    commandes = []
    for i, cmd in enumerate(pre):
        commandes.append(_commande_liste(cmd, f'{chemin}.pre_start[{i}]'))
    return {'pre_start': commandes}


def valider(manifeste) -> dict:
    """Vérifie le manifeste et renvoie sa forme normalisée."""
    if not isinstance(manifeste, dict):
        raise ManifesteInvalide('le manifeste doit être un objet JSON')
    type_artefact = manifeste.get('type_artefact', 'docker')
    if type_artefact in TYPES_PREVUS:
        raise ManifesteInvalide(f'type « {type_artefact} » pas encore pris en charge (ADR-002 : images Docker d\'abord)')
    if type_artefact not in TYPES_PRIS_EN_CHARGE:
        raise ManifesteInvalide(f'type d\'artefact inconnu : {type_artefact!r}')

    image = manifeste.get('image', '')
    if not isinstance(image, str) or not _IMAGE.match(image):
        raise ManifesteInvalide('image : référence épinglée par digest attendue (dépôt@sha256:…)')

    commande = manifeste.get('commande')
    if (not isinstance(commande, list) or not commande
            or not all(isinstance(c, str) and c and '\n' not in c for c in commande)):
        raise ManifesteInvalide('commande : liste non vide de chaînes (commande d\'origine de l\'image)')

    port = manifeste.get('port')
    if not isinstance(port, int) or isinstance(port, bool) or not 1 <= port <= 65535:
        raise ManifesteInvalide('port : entier entre 1 et 65535')

    sante = manifeste.get('sante', '/')
    if not isinstance(sante, str) or not _CHEMIN.match(sante):
        raise ManifesteInvalide('sante : chemin absolu (ex. /sante)')

    variables = _variables(manifeste.get('variables'), 'variables')

    base = manifeste.get('base_de_donnees')
    modeles = None
    if base is not None:
        if not isinstance(base, dict):
            raise ManifesteInvalide('base_de_donnees doit être un objet')
        modeles = _variables(base.get('variables'), 'base_de_donnees.variables')
        if not modeles:
            raise ManifesteInvalide('base_de_donnees.variables : au moins une variable (ex. DATABASE_URL)')
        for nom, modele in modeles.items():
            inconnus = set(_ESPACE_RESERVE.findall(modele)) - _ESPACES_RESERVES
            if inconnus:
                raise ManifesteInvalide(f'base_de_donnees.variables.{nom} : espace réservé inconnu {sorted(inconnus)}')
            if '://' in modele and not _SCHEMA_BASE.match(modele.split('://', 1)[0].lower()):
                raise ManifesteInvalide(
                    f'base_de_donnees.variables.{nom} : schéma refusé (postgres:// ou postgresql:// attendu)')
            if nom in variables:
                raise ManifesteInvalide(f'variable {nom} déclarée deux fois')

    volumes = manifeste.get('volumes') or []
    if not isinstance(volumes, list):
        raise ManifesteInvalide('volumes doit être une liste')
    noms = set()
    for v in volumes:
        if not isinstance(v, dict) or not _VOLUME.match(str(v.get('nom', ''))):
            raise ManifesteInvalide('volumes : {"nom": minuscules-et-tirets, "chemin": chemin absolu}')
        _chemin_volume(v.get('chemin'))
        if v['nom'] in noms:
            raise ManifesteInvalide(f'volume « {v["nom"]} » déclaré deux fois')
        noms.add(v['nom'])

    hooks = _hooks(manifeste.get('hooks'), 'hooks')

    return {
        'type_artefact': type_artefact,
        'image': image,
        'commande': list(commande),
        'port': port,
        'sante': sante,
        'variables': variables,
        'base_de_donnees': {'variables': modeles} if modeles is not None else None,
        'volumes': [{'nom': v['nom'], 'chemin': v['chemin']} for v in volumes],
        'hooks': hooks,
    }


def _yaml(valeur: str) -> str:
    """Chaîne YAML sûre (JSON est un sous-ensemble de YAML) ; `$` doublé pour
    que Docker Compose ne l'interprète pas."""
    return json.dumps(valeur.replace('$', '$$'), ensure_ascii=False)


def pour_compose(manifeste: dict, registre: str) -> dict:
    """Contexte du gabarit de la pile pour un manifeste validé."""
    m = valider(manifeste)
    environnement = [(nom, _yaml(valeur)) for nom, valeur in sorted(m['variables'].items())]
    base = m['base_de_donnees']
    if base:
        environnement.append(('AMANE_MODELES', _yaml(json.dumps(base['variables'], ensure_ascii=False, sort_keys=True))))
    return {
        'image': f'{registre}/{m["image"]}',
        'commande': _yaml_liste(m['commande']),
        'port': m['port'],
        'sante': m['sante'],
        'environnement': environnement,
        'base': bool(base),
        'pre_start': _yaml(json.dumps(m['hooks']['pre_start'], ensure_ascii=False)) if m['hooks'] else None,
        'volumes': [{'cle': f'app-{v["nom"]}', 'chemin': v['chemin']} for v in m['volumes']],
    }


def _yaml_liste(elements) -> str:
    return '[' + ', '.join(_yaml(e) for e in elements) + ']'
