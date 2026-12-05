// Package maillage relie les machines d'une PME par un tunnel WireGuard en
// espace utilisateur (F2b, BUGS_ET_CORRECTIFS_SECURITE.md) : etcd, PostgreSQL
// et Patroni n'écoutent plus sur le réseau local, seul un port UDP l'est, et il
// ne répond qu'aux machines du cluster.
//
// Confiance : les clés publiques passent par le portail de l'éditeur, seul lieu
// commun avant qu'etcd n'existe. Le portail n'est qu'une boîte aux lettres :
// chaque annonce est authentifiée par une clé dérivée du CODE DE CLUSTER, créé
// par la première machine et saisi par l'administrateur sur les suivantes. Le
// portail ignore ce code : il ne peut ni ajouter une machine ni en modifier une.
//
// Aucune primitive maison : WireGuard est l'implémentation officielle
// (golang.zx2c4.com/wireguard), HMAC et HKDF viennent de la bibliothèque
// standard.
package maillage

import (
	"crypto/hkdf"
	"crypto/rand"
	"crypto/sha256"
	"encoding/base32"
	"errors"
	"strings"
)

// Le code porte 120 bits d'aléa : les annonces étant visibles du portail, il
// doit résister à une recherche hors ligne. 24 caractères, plus un caractère de
// contrôle qui signale une faute de frappe avant toute tentative.
const (
	octetsCode    = 15
	alphabetCode  = "0123456789ABCDEFGHJKMNPQRSTVWXYZ" // Crockford : ni I, L, O ni U
	longueurCode  = 25
	tailleGroupe  = 5
	infoControle  = "amane-maillage/v1/controle"
	infoAnnonce   = "amane-maillage/v1/annonce"
	infoPrepartag = "amane-maillage/v1/prepartagee"
)

var base32Code = base32.NewEncoding(alphabetCode).WithPadding(base32.NoPadding)

// ErrCodeInvalide : le code saisi n'a pas la bonne forme (faute de frappe).
var ErrCodeInvalide = errors.New("code de cluster invalide : vérifier la saisie")

// Code est le code de cluster. Sa valeur ne doit jamais être journalisée :
// String la masque ; Afficher la rend, pour la seule remise à l'administrateur.
type Code struct{ secret [octetsCode]byte }

// String masque le code dans les journaux et les messages d'erreur.
func (Code) String() string { return "[REDACTED]" }

// GoString masque aussi le code dans un affichage %#v.
func (Code) GoString() string { return "[REDACTED]" }

// NouveauCode tire un code de cluster aléatoire.
func NouveauCode() (Code, error) {
	var c Code
	_, err := rand.Read(c.secret[:])
	return c, err
}

// Afficher rend le code tel que l'administrateur le recopie : cinq groupes de
// cinq caractères.
func (c Code) Afficher() string {
	brut := base32Code.EncodeToString(c.secret[:]) + c.controle()
	var groupes []string
	for i := 0; i < len(brut); i += tailleGroupe {
		groupes = append(groupes, brut[i:i+tailleGroupe])
	}
	return strings.Join(groupes, "-")
}

func (c Code) controle() string {
	h := sha256.Sum256(append([]byte(infoControle), c.secret[:]...))
	return string(alphabetCode[h[0]&31])
}

// LireCode lit un code saisi à la main : casse, espaces et tirets sont libres,
// et les caractères que l'alphabet évite sont lus comme leurs sosies.
func LireCode(saisie string) (Code, error) {
	brut := strings.NewReplacer("-", "", " ", "", "\t", "", "\r", "", "\n", "",
		"O", "0", "I", "1", "L", "1").Replace(strings.ToUpper(saisie))
	if len(brut) != longueurCode {
		return Code{}, ErrCodeInvalide
	}
	octets, err := base32Code.DecodeString(brut[:longueurCode-1])
	if err != nil || len(octets) != octetsCode {
		return Code{}, ErrCodeInvalide
	}
	var c Code
	copy(c.secret[:], octets)
	if brut[longueurCode-1:] != c.controle() {
		return Code{}, ErrCodeInvalide
	}
	return c, nil
}

// deriver tire du code une clé de 32 octets propre à un usage (HKDF-SHA256).
func (c Code) deriver(info string) ([]byte, error) {
	return hkdf.Key(sha256.New, c.secret[:], nil, info, 32)
}

// clePrepartagee est la clé WireGuard partagée par deux machines, en plus de
// leurs clés publiques : une clé publique qui se serait glissée dans la liste
// ne suffirait pas à ouvrir un tunnel. La même des deux côtés.
func (c Code) clePrepartagee(a, b ClePublique) ([]byte, error) {
	x, y := a.Texte(), b.Texte()
	if x > y {
		x, y = y, x
	}
	return c.deriver(infoPrepartag + "|" + x + "|" + y)
}
