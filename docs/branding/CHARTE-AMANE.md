# Charte de marque AMANE

Version 1.0 — 2026-12-06. Elle s'applique à la console (`frontend/`), au pitch, aux réseaux et au dépôt public.

---

## 1. Le nom

**AMANE** vient de l'arabe *amān* (أمان) : la sécurité, la sûreté, la confiance accordée. C'est exactement ce que le produit garantit : les données de la PME sont **en sûreté chez elle**, et personne d'autre ne les lit.

- S'écrit toujours **AMANE**, en capitales, sans accent ni point.
- Le produit s'appelle AMANE. Ne plus écrire « SaaS Souverain », qui décrit la catégorie et non la marque.

## 2. La promesse et la signature

| Élément | Texte |
|---|---|
| Signature (sous le logo) | **Vos données restent chez vous** |
| Promesse longue | Personne d'autre que la PME ne voit ses données en clair : ni AMANE, ni le relais, ni l'éditeur du SaaS hébergé. |
| Message éditeur (B2B) | Votre SaaS, installé chez vos clients, sans changer une ligne de code. |
| Message PME | Votre logiciel continue de tourner, même sans Internet, et vos données ne quittent pas vos murs. |

## 3. Le logo

**Concept** : un bouclier (la protection) qui porte un **A** blanc (AMANE). La barre du A est un trait **or** : la clé, le verrou. Elle rappelle que la clé (la DEK) reste chez la PME.

| Fichier | Usage |
|---|---|
| `frontend/public/amane-logo-sombre.svg` | Logo complet sur fond clair (slides, documents, page de connexion) |
| `frontend/public/amane-logo-clair.svg` | Logo complet sur fond sombre (barre latérale, slides sombres, bannière LinkedIn) |
| `frontend/public/amane-symbole.svg` | Symbole seul sur fond clair, avatar des réseaux |
| `frontend/public/amane-symbole-clair.svg` | Symbole seul sur fond sombre (liseré or) |
| `frontend/public/favicon.svg` | Onglet du navigateur |

**Règles.**

- Zone de protection : laisser autour du logo un vide au moins égal à la hauteur de la barre or × 3.
- Taille minimale du symbole : 24 px à l'écran. En dessous de 160 px de large, utiliser le symbole seul plutôt que le logo complet.
- **Interdits** : déformer le logo, changer ses couleurs, le poser sur une photo chargée, l'entourer d'une ombre, le mettre en rouge.

## 4. Les couleurs

Les couleurs sont des variables CSS dans `frontend/src/index.css`. Dans le code, utiliser **toujours la variable**, jamais la valeur hexadécimale.

| Rôle | Nom | Hex | Variable | Usage |
|---|---|---|---|---|
| Primaire | Bleu souverain | `#14507A` | `--brand` | Boutons principaux, liens, titres de section, élément actif |
| Primaire foncé | Bleu profond | `#0C3553` | `--brand-dark` | Survol, dégradés |
| Fond sombre | Encre | `#0A1B2A` | `--ink`, `--sidebar-bg` | Barre latérale, page de connexion, slides de titre |
| Accent | Or sable | `#C8962E` | `--accent` | Filets, icônes, pastilles, barre du logo |
| Accent texte | Or profond | `#8A6518` | `--accent-dark` | Or **lisible** sur fond clair (chiffres clés) |
| Fond | Brume | `#F4F6F9` | `--content-bg` | Fond des pages |
| Surface secondaire | Bleu pâle | `#EAF0F5` | `--surface-alt` | En-têtes de tableau, blocs de code |
| Bordure | | `#DCE3EA` | `--border` | |
| Texte | | `#0E1A25` / `#4A5B6B` / `#8494A4` | `--text-primary` / `--text-secondary` / `--text-muted` | |

**Pourquoi le bleu et l'or.** Le bleu inspire la confiance et la rigueur : c'est la couleur des acteurs de la sécurité et de la banque, la cible attendue d'un produit de souveraineté. L'or apporte une chaleur, un ancrage local et un côté « précieux » (vos données valent de l'or). Le **rouge est réservé aux alertes** (« vos données ne sont plus protégées », quorum perdu). Une marque rouge brouillerait ces signaux dans une console de supervision.

**Contrastes (WCAG).**

| Combinaison | Ratio | Verdict |
|---|---|---|
| Bleu souverain sur blanc | 8,5 : 1 | Tout texte |
| Blanc sur Encre | 17,5 : 1 | Tout texte |
| Or sable sur Encre | 6,5 : 1 | Tout texte |
| Or profond sur blanc | 5,3 : 1 | Tout texte |
| **Or sable sur blanc** | 2,7 : 1 | **Jamais pour du texte** : décor seulement |
| Texte atténué sur blanc | 3,1 : 1 | Métadonnées en 14 px ou plus, jamais une information essentielle |

**Couleurs d'état** (inchangées, communes à toute la console) : succès `#2A7A3B`, avertissement ambre, danger `#B01520`.

## 5. La typographie

| Support | Police |
|---|---|
| Console | Police système (`Segoe UI`, `system-ui`) : pas de chargement réseau. Une PME peut être hors ligne |
| Pitch, réseaux, documents | **Inter** (libre, Google Fonts) : titres en 700, texte en 400 |
| Code, empreintes, digests | Police à chasse fixe (`monospace`) |

Le mot-symbole AMANE s'écrit en Inter 700, espacement des lettres élargi (environ 0,12 em).

## 6. Le ton

**AMANE parle comme un ingénieur de confiance** : précis, calme, sans jargon inutile. Toujours en français, vouvoiement.

| On fait | On évite |
|---|---|
| Des promesses vérifiables : « bascule en moins de 6 s, mesurée » | Les superlatifs : « la solution la plus sécurisée du marché » |
| Une phrase simple pour le gérant : « Vos données ne sont plus protégées : un serveur est arrêté. » | Le jargon brut : « sync_standby absent, mode non strict » |
| Dire les limites : « la rotation de clé arrive dans la prochaine version » | Cacher ce qui n'est pas prêt |
| Parler de la PME et de l'éditeur, de ce qu'ils gagnent | Parler de la technique pour elle-même |
| L'alerte avec la marche à suivre | L'alerte qui inquiète sans dire quoi faire |

**Deux registres, une seule voix.**

- **Éditeur (CTO)** : technique et factuel. Les preuves (mesures, tests, code ouvert) passent avant les adjectifs.
- **PME (gérant)** : simple, rassurant, orienté action. Aucun acronyme sans explication.

## 7. Les déclinaisons

| Support | Application |
|---|---|
| **Console** (prototype) | Logo et palette appliqués (barre latérale Encre, actions en Bleu souverain, filets Or). Onglet « AMANE — Console » |
| **Pitch** | Slide de titre sur fond Encre avec le logo clair. Slides de contenu sur fond blanc, titres en Bleu souverain, un chiffre clé en Or profond par slide au plus |
| **LinkedIn** | Avatar : symbole sur fond blanc. Bannière : fond Encre, logo clair, signature. Les posts montrent une preuve (mesure, test, schéma), dans le ton du § 6 |
| **GitHub** | Logo sombre en tête du README, signature en sous-titre, badges CI |

## 8. Ce que la charte remplace

Jusqu'au 2026-12-06, la console utilisait le logo et la palette rouge et or d'EL BARAA CONSULT (`frontend/public/logoentreprise.png` et `palette_couleurs_el_baraa_consult_md.md`), sous le nom « SaaS Souverain ». Ces fichiers ne sont plus utilisés par la console.
