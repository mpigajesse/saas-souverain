# Expérience Odoo 17 à travers AMANE — 2026-12-06

Vraie application PME (Odoo 17 CE, HTTPS via l'éditeur) déployée par AMANE : **manifeste → registre → compose →
lancement → métier → bascule → sauvegarde → restauration**. Conclusion : l'application est servie par le socle,
les données ne sont **pas perdues** (0 écriture métier perdue), et la restauration jour 7 est **fidèle**.

## Montage

- Application portail : **Odoo 17.0**, éditeur Odoo S.A., manifeste validé, image épinglée
  `editeurs/odoo@sha256:94afce4bda54095b67f1040e3e12847776d22ad8591d977f480dabb7dc9a4a04`
  (`docker pull odoo:17` sur Docker Hub, poussée au registre de l'éditeur, digest vérifié par `image_presente`).
- Déclaration portail : `tenants.manifeste.valider` → `Application` `60e7f7f7…` statut `validee`, rattachée à la
  licence active `e60654da…` du tenant *Banc* — c'est cette licence qui autorise le `pull` de la PME (api_registre).
- Manifeste : `commande ["/entrypoint.sh","odoo","-d","application"]`, port 8069, santé `/web/health`,
  `variables` `ODOO_RC`, `base_de_donnees.variables` `{HOST,PORT,USER,PASSWORD}` (rendus `{hote},{port},…`),
  `hooks.pre_start` : `-d application -i base --stop-after-init --without-demo=all --no-http`.
- **Pas de volume** : l'image Odoo exige que le filestore reste en couche conteneur (la propriété d'un volume
  nommé n'est pas gérée par AMANE, et la couche `sudo: odoo` du Dockerfile écraserait les droits). Conséquence
  actée : **le filestore n'est pas sauvegardé** (seule la base l'est) — limite à écrire dans l'offre.
- Machines : m1/m2 à **6 Go / 4 vCPU** (m3 témoin 2 Go / 2 vCPU). Image pré-tirée via le tunnel
  (2,75 Go → ~650 Mo compressés ; `pull` ~20 min sur m1 et m2 en parallèle, login au registre avec le jeton).

## Déploiement (16:34 UTC)

`docker compose up -d` sur m1 puis m2 : `amane-init` prépare les secrets applicatifs
(`/amane/secrets-application/application.env`, identifiants DB réutilisés), le `pre_start` initialise la base
`application` (`-i base --stop-after-init`), puis la commande de service démarre :

```
[16:34:18] m1 : conteneur amane-application démarré
[16:34:54] m1 : modules Odoo chargés (12 modules), /web/health → {"status":"pass"} en ~40 s
[16:35:41] m2 : registre chargé en 27,9 s, /web/health → pass en ~50 s
```

La base `application` (schéma listmonk obsolète) a été **drop/recreate** au préalable (propriétaire `application`).

## Parcours métier via XML-RPC (au travers d'AMANE)

Sur `https://192.168.122.11:9001` (invité m1) puis sur m2 — mêmes identifiants (admin), XML-RPC :

```
odoo_version=17.0-20260908  uid=2  module_sale → installé (post-installation du module sale)
partenaire créé (id 7) · produit créé (id 1, 1 200,00 €)
commande_creee=1 → S00001 · état=sale · montant=2760,00 € (2 × 1 200 + TVA)
total_commandes=1
```

## Multi-appareils

m1 et m2 servent la **même** commande S00001 (`sale` 2760,00 €) : l'état de session XML-RPC est commun, les
deux instances Odoo lisent la même base via PostgreSQL primaire/standby.

## Bascule primaire réelle (16:37 UTC)

```
16:37:20 virsh destroy amane-m1            # coupure réelle de la VM primaire
+3 s      m2 /web/health → 200            # Patroni a promu m2 (pas d'intervention)
          m2 role : primaire (recovery=f)
          m2 sert S00001 (données intactes après la coupure)
16:38     nouvelle commande S00034 saisie APRÈS la bascule → visible immédiatement
16:40     m1 redémarrée → revient réplique (recovery=t), /web/health pass
          contrôle pilote : « Cluster sain, primaire : amane-m2 »
```

**0 perte** pendant la coupure ; la reprise est celle du socle (postes automatiques, réplication Patroni).

### Détail : droits d'accès Odoo après la bascule

Après le retour de m1, son instance refusait `sale.order` (ACL). Cause : le **registre Odoo** de m1 datait
d'avant l'installation du module Vente, et le groupe d'accès n'était pas affecté (les bases des deux machines
étaient pourtant identiques — `orders=2`, `sale_rules=6`, mêmes groupes dans les deux bases). L'octroi du groupe
`sales_team.group_sale_manager` (id 23) à l'utilisateur, par écriture XML-RPC, a rétabli l'accès des deux postes
(on a aussi redémarré l'instance m1). À noter pour l'exploitant : Odoo ne propage pas la sécurité par simple
redémarrage, l'administration des droits se fait dans la console Odoo.

## Sauvegarde et restauration (jour 7 — dimanche)

```
19:42:05  sauvegarder immédiat depuis m2 (primaire) :
          → Sauvegarde amane : sauvegarde-amane-7        (43 834 octets chiffrés)
          → Sauvegarde application : sauvegarde-application-7 (3 589 601 octets)
19:43     écriture d'une commande S00036 (3 commandes au total) — à « perdre »
19:44     restaurer --base amane --jour 7 / --base application --jour 7 :
          → « Base application restaurée depuis la sauvegarde du 2026-12-06 (jour 7) »
          → orders : 2 · S00001 S00034     (S00036 retirée !)
          → admin_dans_groupe_vente(23) : 1  (la sauvegarde contenait bien les droits)
          → m1 et m2 servent à nouveau exactement ces 2 commandes après redémarrage des instances
```

La restauration est **fidèle** : la ligne `res_groups_users_rel(uid=2,gid=23)` créée **avant** la sauvegarde est
rendue par la restauration, et la commande créée **après** la sauvegarde a disparu.

### Comportement Odoo rencontré (à documenter pour l'exploitant)

Le groupe 23 revenu par la restauration (vérifié `admin_dans_23=1` sur le primaire immédiatement après
`pg_restore`) **disparaît ensuite au redémarrage complet de l'instance Odoo** (`docker restart amane-application`).
Repro minimal : insérer la ligne en SQL direct, `docker restart amane-application` → la ligne est retirée.
Diagnostic : c'est **Odoo** qui réinitialise la composition des groupes de son utilisateur de base lors du
chargement du registre (comportement de l'application, pas du socle AMANE). Manuel : passer par l'interface
Odoo ou un module de personnalisation pour les droits persistants.

## Limites de l'expérience (à reprendre dans l'offre)

1. **Filestore non sauvegardé** : pièces jointes et rapports restent dans la couche conteneur — AMANE ne
   sauvegarde que la base (la couche du conteneur n'est pas reprise). Un vrai client doit confier le filestore
   à un volume persistant managé par l'éditeur (hors champ AMANE).
2. **Propriété des volumes** non pilotée pour les applications (d'où l'absence de volume ici).
3. **Groupe sécurité Odoo** : les droits affectés hors de la console ne survivent pas au redémarrage Odoo
   (comportement applicatif, cf. ci-dessus).
4. Une seule application par tenant testée sur ce banc ; le registre ne référence que l'application de la
   licence active (les autres publient au registre mais ne sont pas tirées).

## Enseignements pour la campagne

- La chaîne **manifeste → registre → compose → pré-tirage → `pre_start` → health** fonctionne de bout en bout
  avec une vraie image métier, sans binarisation pour Odoo.
- La **récupération REST** (sauvegarde/restauration du jour 7) est **indépendante du schéma applicatif** :
  `pg_restore --clean` a rendu la base Odoo exactement à son état sauvegardé.
- La **bascule primaire** s'applique telle quelle à une application lecture/écriture (PostgreSQL), avec 0 perte.
- Reste à couvrir hors de cette campagne : restauration avec volume applicatif (filestore), protection du
  `data_dir` d'Odoo, et dimensionnement réel d'Odoo (cette base fait ~60 Mo : 2 commandes, module `sale`)
  avant toute promesse commerciale.
