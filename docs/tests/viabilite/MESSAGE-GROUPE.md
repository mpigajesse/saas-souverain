# Message au groupe — clôture de la campagne de viabilité (2026-12-06)

_Mode d'emploi : copier le bloc ci-dessous dans le canal/forum de l'équipe. Les liens de
preuves sont relatifs au dépôt, branche `campagne/viabilite-securite` (PR #8)._

---

## 🏁 Campagne de viabilité AMANE terminée — GO limité, PR #8 à arbitrer

**La campagne est bouclée**, toutes portes jouées de V1 à V14 + perte totale (V4) + une vraie application PME
(Odoo 17) à travers AMANE. Rien n'est fusionné : **PR #8 ouverte et CI verte**, en attente de votre arbitrage.

### Ce qui est prouvé

- **Ne rien perdre** : **0 écriture confirmée perdue** sur ~**420 000** hors `calme` (V1/V2/V3/V12/V13/V14),
  **et 0 sur 1 723 211** pendant le `calme` 24 h ; le pilote sait échouer (V2 sur l'ancien code : 20/20 perdues).
- **Perte totale récupérable** : les 3 VM détruites (`virsh destroy` + qcow2 supprimés) ; une **passphrase + 2 feuilles**
  ou le **bloc imprimé seul** (relais injoignable) reconstituent la DEK ; restauration jour 7 :
  **35 180 contacts, empreinte identique**, contact ajouté, **0 perte**, **21 min 39 s** ; banc reformé à 3 nœuds.
  Passphrase fausse / part corrompue / en double : refusées.
- **Bascule** : V12/V13 50/50 et 20/20 sans bascule non demandée ; coupure réelle du primaire sur Odoo →
  nouveau primaire en **3 s, 0 perte**.
- **Odoo 17 déployé par AMANE** : manifeste validé, image épinglée par digest, `pre_start` initialise la base,
  `/web/health` pass en ~40 s ; parcours métier XML-RPC (commande confirmée), multi-appareils (m1/m2 servent les
  mêmes données), **sauvegarde/restauration jour 7 fidèle** (données post-sauvegarde retirées, droits rendus).
- **Sécurité** : maillage WireGuard (V7), registre refuse les tiers (V11), canari invisible (V5), l'application ne
  sort pas (V6a), V2 corrigé.

### Ce qui bloque le GO strict (verdict détaillé dans `RESULTATS.md`)

1. **V1 — seuil 5 s non tenu** : médiane 5,7 s, pire 7,1 s, **0 perte**. → Décision 5 : relever à 6 s ou optimiser.
2. **V9c — défaut réel** : avec le maillage actif, la licence n'est pas contrôlée avant l'entrée dans etcd
   (3ᵉ serveur accepté malgré 2 postes). → corriger en **branche dédiée** avant de recommander le maillage par défaut.
3. **V8 — disque non chiffré** au repos → refuser l'installation pour un vrai client.
4. **`calme` 24 h hors seuil (6,51 s)** : **0 perte, 0 bascule** ; cause = support du banc (qcow2 sur `fuseblk`,
   DEF-09), seuil non déplacé.
5. **V14 — latences non tenues, intégrité parfaite** : goulot **listmonk** (pas le socle) ; à dimensionner dans l'offre.

### Décisions demandées

- **PR #8 (merger `campagne/viabilite-securite` dans `integration-v3` ?)** — oui / non / attendre.
- Décisions **1, 2, 5, 6 et 7** du README à ratifier ; V9c corrigé en branche ; V1/V14 rejoués hors `fuseblk`
  avant toute promesse.

### Recommandation

**GO limité** : démonstration sur **données fictives** (le « ne rien perdre » et la reprise après perte totale sont
prouvés). **NO-GO pour un client pilote réel** tant que la décision 5 (V1), V9c et V8 ne sont pas traités.

Preuves : `docs/tests/viabilite/RESULTATS.md` (conclusion 1 page), `preuves/2026-12-06/` (V4, **odoo.md**),
`REGISTRE.md` (26 prévus / 17 PASS / 7 FAIL / 0 bloqué / 2 non tenus), `DEFAUTS.md` (DEF-01…12).

### À noter en plus

- **Jeton d'enregistrement du banc régénéré** (S2b) après son exposition dans les transcriptions : l'ancien reste
  accepté jusqu'au **2026-12-13** (fenêtre de recouvrement, compromis voulu) ; le nouveau a été propagé sur les
  machines sans être affiché.
- **Limite d'offre Odoo à écrire** : le filestore reste en **couche conteneur non sauvegardée** (pas de volume
  applicatif, propriété non pilotée par AMANE) — seule la base est sauvegardée/restaurée. Voir `preuves/2026-12-06/odoo.md`.
