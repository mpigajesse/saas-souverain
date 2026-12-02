package maillage

import (
	"crypto/hmac"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"net/netip"
	"regexp"
	"strings"
)

// NumeroMax borne le numéro d'une machine : il fixe son adresse dans le tunnel
// (10.10.1.<numéro>) et ses ports locaux.
const NumeroMax = 254

// tailleAnnonceMax borne ce qui vient du portail avant toute analyse.
const tailleAnnonceMax = 1024

// ErrAnnonceRefusee : annonce illisible, ou qui n'a pas été produite par une
// machine connaissant le code du cluster.
var ErrAnnonceRefusee = errors.New("annonce refusée")

var nomMachine = regexp.MustCompile(`^[A-Za-z0-9][A-Za-z0-9_.-]{0,62}$`)

// ClePublique est une clé publique WireGuard (X25519).
type ClePublique [32]byte

// Texte rend la clé en base64, la forme usuelle de WireGuard.
func (k ClePublique) Texte() string { return base64.StdEncoding.EncodeToString(k[:]) }

func lireClePublique(s string) (ClePublique, error) {
	b, err := base64.StdEncoding.DecodeString(s)
	if err != nil || len(b) != len(ClePublique{}) {
		return ClePublique{}, fmt.Errorf("%w : clé publique illisible", ErrAnnonceRefusee)
	}
	return ClePublique(b), nil
}

// Machine est une machine du cluster telle qu'elle s'annonce aux autres. Rien
// n'y est secret.
type Machine struct {
	Numero   int            // 1..NumeroMax, fixé à l'installation
	Nom      string         // nom de la machine (membre etcd et Patroni)
	Adresse  netip.AddrPort // adresse UDP sur le réseau de la PME
	Cle      ClePublique
	Revision int64 // croît à chaque nouvelle annonce de cette machine
}

type corpsAnnonce struct {
	Version  int    `json:"v"`
	Numero   int    `json:"numero"`
	Nom      string `json:"nom"`
	Adresse  string `json:"adresse"`
	Cle      string `json:"cle"`
	Revision int64  `json:"revision"`
}

// reseauPartage est la plage 100.64.0.0/10 (Tailscale, CGNAT).
var reseauPartage = netip.MustParsePrefix("100.64.0.0/10")

// adressePrivee : le maillage reste dans la PME. Une machine n'ouvre jamais de
// tunnel vers une adresse d'Internet, même si une annonce authentique le
// demandait (code divulgué).
func adressePrivee(a netip.Addr) bool {
	a = a.Unmap()
	return a.IsPrivate() || a.IsLinkLocalUnicast() || a.IsLoopback() || reseauPartage.Contains(a)
}

func (m Machine) valider() error {
	switch {
	case m.Numero < 1 || m.Numero > NumeroMax:
		return fmt.Errorf("%w : numéro %d hors de 1..%d", ErrAnnonceRefusee, m.Numero, NumeroMax)
	case !nomMachine.MatchString(m.Nom):
		return fmt.Errorf("%w : nom de machine invalide", ErrAnnonceRefusee)
	case !m.Adresse.IsValid() || m.Adresse.Port() == 0:
		return fmt.Errorf("%w : adresse invalide", ErrAnnonceRefusee)
	case !adressePrivee(m.Adresse.Addr()):
		return fmt.Errorf("%w : %s n'est pas une adresse de réseau privé", ErrAnnonceRefusee, m.Adresse)
	case m.Cle == ClePublique{}:
		return fmt.Errorf("%w : clé publique nulle", ErrAnnonceRefusee)
	}
	return nil
}

// Annoncer produit l'annonce de la machine : `base64(JSON).base64(HMAC)`. Le
// sceau porte sur les octets transmis : aucune mise en forme à reproduire.
func (c Code) Annoncer(m Machine) (string, error) {
	if err := m.valider(); err != nil {
		return "", err
	}
	corps, err := json.Marshal(corpsAnnonce{
		Version: 1, Numero: m.Numero, Nom: m.Nom, Adresse: m.Adresse.String(),
		Cle: m.Cle.Texte(), Revision: m.Revision,
	})
	if err != nil {
		return "", err
	}
	texte := base64.RawURLEncoding.EncodeToString(corps)
	sceau, err := c.sceller(texte)
	if err != nil {
		return "", err
	}
	return texte + "." + base64.RawURLEncoding.EncodeToString(sceau), nil
}

func (c Code) sceller(texte string) ([]byte, error) {
	cle, err := c.deriver(infoAnnonce)
	if err != nil {
		return nil, err
	}
	h := hmac.New(sha256.New, cle)
	h.Write([]byte(texte))
	return h.Sum(nil), nil
}

// Verifier rend la machine décrite par une annonce, si elle a bien été produite
// avec ce code. Rien n'est interprété avant la vérification du sceau.
func (c Code) Verifier(annonce string) (Machine, error) {
	if len(annonce) > tailleAnnonceMax {
		return Machine{}, fmt.Errorf("%w : trop longue", ErrAnnonceRefusee)
	}
	texte, s, ok := strings.Cut(annonce, ".")
	if !ok {
		return Machine{}, fmt.Errorf("%w : forme inconnue", ErrAnnonceRefusee)
	}
	recu, err := base64.RawURLEncoding.DecodeString(s)
	if err != nil {
		return Machine{}, fmt.Errorf("%w : sceau illisible", ErrAnnonceRefusee)
	}
	attendu, err := c.sceller(texte)
	if err != nil {
		return Machine{}, err
	}
	if !hmac.Equal(recu, attendu) {
		return Machine{}, fmt.Errorf("%w : sceau incorrect (autre code de cluster)", ErrAnnonceRefusee)
	}
	corps, err := base64.RawURLEncoding.DecodeString(texte)
	if err != nil {
		return Machine{}, fmt.Errorf("%w : corps illisible", ErrAnnonceRefusee)
	}
	var b corpsAnnonce
	if err := json.Unmarshal(corps, &b); err != nil || b.Version != 1 {
		return Machine{}, fmt.Errorf("%w : version ou corps inconnu", ErrAnnonceRefusee)
	}
	adresse, err := netip.ParseAddrPort(b.Adresse)
	if err != nil {
		return Machine{}, fmt.Errorf("%w : adresse illisible", ErrAnnonceRefusee)
	}
	cle, err := lireClePublique(b.Cle)
	if err != nil {
		return Machine{}, err
	}
	m := Machine{Numero: b.Numero, Nom: b.Nom, Adresse: adresse, Cle: cle, Revision: b.Revision}
	return m, m.valider()
}
