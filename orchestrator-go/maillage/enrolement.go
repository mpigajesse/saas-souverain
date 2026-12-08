package maillage

import (
	"context"
	"crypto/ecdh"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"net/netip"
	"os"
	"path/filepath"
	"slices"
	"strings"
)

// Erreurs d'enrôlement que l'administrateur doit lire : réessayer ne sert à rien
// (voir Definitive).
var (
	ErrCodeRequis    = errors.New("d'autres machines de la PME sont déjà installées : saisir le code de cluster, affiché par la première")
	ErrCodeIncorrect = errors.New("aucune machine annoncée ne connaît ce code de cluster : vérifier le code saisi")
	ErrDejaEnrolee   = errors.New("cette machine appartient déjà à un cluster, avec un autre code")
)

// Definitive dit si une erreur d'enrôlement demande une action humaine.
func Definitive(err error) bool {
	for _, d := range []error{ErrCodeRequis, ErrCodeIncorrect, ErrDejaEnrolee, ErrComplet, ErrAnnonceRefusee} {
		if errors.Is(err, d) {
			return true
		}
	}
	return false
}

// Boite est la boîte aux lettres du portail : les annonces du tenant, rangées à
// l'instant de leur dernière modification. Elle n'est pas de confiance.
type Boite interface {
	Lister(ctx context.Context) ([]string, error)
	// Publier pose ou remplace l'annonce de la machine de cette clé, et rend
	// la liste à jour.
	Publier(ctx context.Context, cle, annonce string) ([]string, error)
}

const (
	fichierCle  = "cle-privee"
	fichierCode = "code"
	fichierEtat = "etat.json"
)

// Local est l'identité de cette machine dans le maillage et ce qu'elle sait des
// autres. Conservé dans un dossier privé : une fois enrôlée, elle redémarre sans
// le portail.
type Local struct {
	Soi      Machine // Numero nul tant que la machine n'est pas enrôlée
	Cle      *ecdh.PrivateKey
	Registre *Registre

	dossier  string
	code     Code
	aUnCode  bool
	premiere bool // le code a été créé ici
	annonce  string
}

type etatJSON struct {
	Premiere bool     `json:"premiere"`
	Annonce  string   `json:"annonce"` // la sienne, vide tant que non enrôlée
	Pairs    []string `json:"pairs"`
}

// Charger lit l'état du dossier privé ; la clé privée est créée au premier
// appel et ne quitte jamais ce dossier.
func Charger(dossier string) (*Local, error) {
	l := &Local{dossier: dossier}
	var err error
	if l.Cle, err = chargerCle(filepath.Join(dossier, fichierCle)); err != nil {
		return nil, err
	}
	l.Soi.Cle = ClePublique(l.Cle.PublicKey().Bytes())

	b, err := os.ReadFile(filepath.Join(dossier, fichierCode))
	if err == nil {
		if l.code, err = LireCode(string(b)); err != nil {
			return nil, err
		}
		l.aUnCode = true
	} else if !errors.Is(err, os.ErrNotExist) {
		return nil, err
	}
	l.Registre = NouveauRegistre(l.code, l.Soi.Cle)

	b, err = os.ReadFile(filepath.Join(dossier, fichierEtat))
	if errors.Is(err, os.ErrNotExist) {
		return l, nil
	}
	if err != nil {
		return nil, err
	}
	var e etatJSON
	if err := json.Unmarshal(b, &e); err != nil {
		return nil, fmt.Errorf("état du maillage illisible : %w", err)
	}
	l.premiere = e.Premiere
	if e.Annonce != "" {
		m, err := l.code.Verifier(e.Annonce)
		if err != nil || m.Cle != l.Soi.Cle {
			return nil, errors.New("état du maillage incohérent avec la clé ou le code de cette machine")
		}
		l.Soi, l.annonce = m, e.Annonce
	}
	_, refus := l.Registre.Integrer(e.Pairs)
	return l, errors.Join(refus...)
}

func chargerCle(chemin string) (*ecdh.PrivateKey, error) {
	b, err := os.ReadFile(chemin) // #nosec G304 -- dossier privé du maillage, fixé par la pile
	if errors.Is(err, os.ErrNotExist) {
		cle, err := ecdh.X25519().GenerateKey(rand.Reader)
		if err != nil {
			return nil, err
		}
		return cle, ecrire(chemin, base64.StdEncoding.EncodeToString(cle.Bytes()), 0o600)
	}
	if err != nil {
		return nil, err
	}
	// L'erreur de décodage citerait le contenu : elle n'est pas reprise.
	brut, err := base64.StdEncoding.DecodeString(strings.TrimSpace(string(b)))
	if err != nil {
		return nil, errors.New("clé privée du maillage illisible")
	}
	cle, err := ecdh.X25519().NewPrivateKey(brut)
	if err != nil {
		return nil, errors.New("clé privée du maillage illisible")
	}
	return cle, nil
}

// Enrolee dit si la machine a son numéro définitif.
func (l *Local) Enrolee() bool { return l.Soi.Numero != 0 }

// Code rend le code de cluster, s'il est connu.
func (l *Local) Code() (Code, bool) { return l.code, l.aUnCode }

// PoserCode enregistre le code saisi par l'administrateur.
func (l *Local) PoserCode(c Code) error {
	if l.aUnCode && l.code == c {
		return nil
	}
	if l.Enrolee() {
		return ErrDejaEnrolee
	}
	return l.changerCode(c, false)
}

// changerCode écrit l'état avant le code : interrompue entre les deux, la
// machine repart sans code, donc de la même situation.
func (l *Local) changerCode(c Code, premiere bool) error {
	l.code, l.aUnCode, l.premiere = c, true, premiere
	l.Registre = NouveauRegistre(c, l.Soi.Cle)
	if err := l.Enregistrer(); err != nil {
		return err
	}
	return ecrire(filepath.Join(l.dossier, fichierCode), c.Afficher(), 0o600)
}

func (l *Local) oublierCode() error {
	l.code, l.aUnCode, l.premiere = Code{}, false, false
	l.Registre = NouveauRegistre(l.code, l.Soi.Cle)
	if err := os.Remove(filepath.Join(l.dossier, fichierCode)); err != nil {
		return err
	}
	return l.Enregistrer()
}

// Enregistrer écrit l'état sur le disque.
func (l *Local) Enregistrer() error {
	b, err := json.Marshal(etatJSON{Premiere: l.premiere, Annonce: l.annonce, Pairs: l.Registre.Annonces()})
	if err != nil {
		return err
	}
	return ecrire(filepath.Join(l.dossier, fichierEtat), string(b), 0o600)
}

// Enroler donne à la machine son numéro. Sans code, elle est la première de la
// PME et le crée ; `nouveau` autorise cette création même si le portail liste
// encore des machines d'un cluster perdu (action explicite). Déjà enrôlée, elle
// ne fait que noter un changement de nom ou d'adresse, sans joindre le portail.
func (l *Local) Enroler(ctx context.Context, boite Boite, nom string, adresse netip.AddrPort, nouveau bool) error {
	if l.Enrolee() {
		if l.Soi.Nom == nom && l.Soi.Adresse == adresse {
			return nil
		}
		return l.confirmer(Machine{Numero: l.Soi.Numero, Nom: nom, Adresse: adresse, Cle: l.Soi.Cle, Revision: l.Soi.Revision + 1})
	}
	m := Machine{Numero: 1, Nom: nom, Adresse: adresse, Cle: l.Soi.Cle}
	if err := m.valider(); err != nil {
		return err
	}
	annonces, err := boite.Lister(ctx)
	if err != nil {
		return err
	}
	if !l.aUnCode {
		if len(annonces) > 0 && !nouveau {
			return ErrCodeRequis
		}
		c, err := NouveauCode()
		if err != nil {
			return err
		}
		if err := l.changerCode(c, true); err != nil {
			return err
		}
	}
	// Avec un code saisi, la machine rejoint : elle ne crée jamais de cluster,
	// même si le portail prétend qu'il n'y a personne.
	if authentiques, _ := trier(l.code, l.Soi.Cle, annonces); !l.premiere && authentiques == 0 {
		return ErrCodeIncorrect
	}
	// Réserver un numéro (révision 0, ignorée des autres), vérifier qu'aucune
	// machine ne l'a réservé avant, puis seulement le confirmer.
	for range NumeroMax {
		if m.Numero, err = choisirNumero(l.code, l.Soi.Cle, annonces); err != nil {
			return err
		}
		m.Revision = 0
		if annonces, err = l.deposer(ctx, boite, m); err != nil {
			return err
		}
		if _, etrangeres := trier(l.code, l.Soi.Cle, annonces); l.premiere && !nouveau && etrangeres > 0 {
			// Deux « premières » machines installées en même temps : aucune ne
			// doit créer son cluster dans l'ignorance de l'autre.
			return errors.Join(ErrCodeRequis, l.oublierCode())
		}
		n, err := choisirNumero(l.code, l.Soi.Cle, annonces)
		if err != nil {
			return err
		}
		if n != m.Numero {
			continue
		}
		// Au portail avant le disque : interrompue entre les deux, la machine
		// retrouve son numéro dans la liste au démarrage suivant.
		m.Revision = 1
		if annonces, err = l.deposer(ctx, boite, m); err != nil {
			return err
		}
		l.Registre.Integrer(annonces)
		return l.confirmer(m)
	}
	return ErrComplet
}

func (l *Local) deposer(ctx context.Context, boite Boite, m Machine) ([]string, error) {
	a, err := l.code.Annoncer(m)
	if err != nil {
		return nil, err
	}
	return boite.Publier(ctx, m.Cle.Texte(), a)
}

func (l *Local) confirmer(m Machine) error {
	a, err := l.code.Annoncer(m)
	if err != nil {
		return err
	}
	l.Soi, l.annonce = m, a
	return l.Enregistrer()
}

// Synchroniser échange avec le portail : republie l'annonce de cette machine si
// elle y manque ou n'y est plus à jour, et intègre les autres. Elle rend true si
// une machine a été ajoutée ou a changé, et le motif de chaque refus.
func (l *Local) Synchroniser(ctx context.Context, boite Boite) (bool, []error, error) {
	annonces, err := boite.Lister(ctx)
	if err != nil {
		return false, nil, err
	}
	if !slices.Contains(annonces, l.annonce) {
		if annonces, err = boite.Publier(ctx, l.Soi.Cle.Texte(), l.annonce); err != nil {
			return false, nil, err
		}
	}
	change, refus := l.Registre.Integrer(annonces)
	if !change {
		return false, refus, nil
	}
	return true, refus, l.Enregistrer()
}

// Vue est ce que les autres conteneurs de la machine lisent du maillage. Rien
// n'y est secret.
type Vue struct {
	Hote   string `json:"hote"` // nom du conteneur du maillage
	Numero int    `json:"numero"`
	Pairs  []int  `json:"pairs"`
}

// Adresse rend l'adresse d'un service d'une machine, la même partout.
func (v Vue) Adresse(base, numero int) string { return fmt.Sprintf("%s:%d", v.Hote, base+numero) }

const (
	fichierVue = "membres.json"
	fichierEnv = "maillage.env"
)

// Publier écrit la vue pour l'amorçage (`init`), et les adresses que Patroni
// annonce pour le conteneur PostgreSQL (Spilo).
func (l *Local) Publier(dossier, hote string) error {
	v := Vue{Hote: hote, Numero: l.Soi.Numero, Pairs: []int{}}
	for _, m := range l.Registre.Pairs() {
		v.Pairs = append(v.Pairs, m.Numero)
	}
	b, err := json.Marshal(v)
	if err != nil {
		return err
	}
	env := fmt.Sprintf("# Généré par le maillage AMANE — ne pas modifier.\n"+
		"export RESTAPI_CONNECT_ADDRESS='%s'\nexport PG_CONNECT_ADDRESS='%s'\n",
		v.Adresse(BasePatroni, v.Numero), v.Adresse(BasePostgreSQL, v.Numero))
	if err := ecrire(filepath.Join(dossier, fichierEnv), env, 0o644); err != nil {
		return err
	}
	// En dernier : sa présence déclare le maillage prêt.
	return ecrire(filepath.Join(dossier, fichierVue), string(b), 0o644)
}

// LireVue lit la vue écrite par Publier.
func LireVue(dossier string) (Vue, error) {
	var v Vue
	b, err := os.ReadFile(filepath.Join(dossier, fichierVue)) // #nosec G304 -- dossier fixé par la pile
	if err != nil {
		return v, err
	}
	if err := json.Unmarshal(b, &v); err != nil {
		return v, fmt.Errorf("vue du maillage illisible : %w", err)
	}
	if v.Hote == "" || v.Numero < 1 || v.Numero > NumeroMax {
		return v, errors.New("vue du maillage incomplète")
	}
	return v, nil
}

// ecrire remplace un fichier de façon atomique.
func ecrire(chemin, contenu string, mode os.FileMode) error {
	if err := os.WriteFile(chemin+".tmp", []byte(contenu), mode); err != nil {
		return err
	}
	return os.Rename(chemin+".tmp", chemin)
}
