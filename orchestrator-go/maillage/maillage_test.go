package maillage

import (
	"bytes"
	"context"
	"crypto/ecdh"
	"crypto/rand"
	"encoding/base64"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"net"
	"net/netip"
	"os"
	"strings"
	"testing"
	"time"
)

var silencieux = slog.New(slog.NewTextHandler(io.Discard, nil))

func code(t testing.TB) Code {
	t.Helper()
	c, err := NouveauCode()
	if err != nil {
		t.Fatal(err)
	}
	return c
}

func clePrivee(t testing.TB) *ecdh.PrivateKey {
	t.Helper()
	k, err := ecdh.X25519().GenerateKey(rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	return k
}

func machine(t testing.TB, numero int, adresse string) (Machine, *ecdh.PrivateKey) {
	t.Helper()
	k := clePrivee(t)
	return Machine{
		Numero: numero, Nom: fmt.Sprintf("pme-%d", numero), Adresse: netip.MustParseAddrPort(adresse),
		Cle: ClePublique(k.PublicKey().Bytes()), Revision: 1,
	}, k
}

func annoncer(t testing.TB, c Code, m Machine) string {
	t.Helper()
	a, err := c.Annoncer(m)
	if err != nil {
		t.Fatal(err)
	}
	return a
}

// ── Code de cluster ─────────────────────────────────────────────────────────

func TestCodeSaisie(t *testing.T) {
	for i := 0; i < 200; i++ {
		c := code(t)
		texte := c.Afficher()
		if len(texte) != 29 || strings.Count(texte, "-") != 4 {
			t.Fatalf("forme inattendue : %d caractères", len(texte))
		}
		for _, saisie := range []string{texte, strings.ToLower(texte), strings.ReplaceAll(texte, "-", " "), " " + strings.ReplaceAll(texte, "-", "") + "\r\n",
			strings.ReplaceAll(strings.ReplaceAll(texte, "0", "o"), "1", "l")} {
			lu, err := LireCode(saisie)
			if err != nil || lu != c {
				t.Fatalf("saisie équivalente refusée : %v", err)
			}
		}
	}
	for _, faux := range []string{"", "ABCDE", strings.Repeat("U", 25), strings.Repeat("A", 24), strings.Repeat("A", 26)} {
		if _, err := LireCode(faux); !errors.Is(err, ErrCodeInvalide) {
			t.Errorf("%q accepté", faux)
		}
	}
}

// Une faute de frappe est presque toujours vue par le caractère de contrôle.
func TestCodeFauteDeFrappe(t *testing.T) {
	vues, essais := 0, 0
	for i := 0; i < 40; i++ {
		brut := strings.ReplaceAll(code(t).Afficher(), "-", "")
		for p := range brut {
			autre := alphabetCode[(strings.IndexByte(alphabetCode, brut[p])+1)%32]
			essais++
			if _, err := LireCode(brut[:p] + string(autre) + brut[p+1:]); err != nil {
				vues++
			}
		}
	}
	if vues*100 < essais*90 {
		t.Errorf("%d fautes vues sur %d", vues, essais)
	}
}

func TestCodeJamaisAffiche(t *testing.T) {
	c := code(t)
	for _, f := range []string{"%v", "%s", "%+v", "%#v"} {
		if s := fmt.Sprintf(f, c); s != "[REDACTED]" {
			t.Errorf("%s montre %q", f, s)
		}
	}
	var b bytes.Buffer
	slog.New(slog.NewJSONHandler(&b, nil)).Info("essai", "code", c)
	if strings.Contains(b.String(), c.Afficher()) || strings.Contains(b.String(), c.Afficher()[:5]) {
		t.Error("code visible dans le journal")
	}
}

// ── Annonces ────────────────────────────────────────────────────────────────

func TestAnnonceAllerRetour(t *testing.T) {
	c := code(t)
	m, _ := machine(t, 2, "192.168.1.20:51820")
	lue, err := c.Verifier(annoncer(t, c, m))
	if err != nil || lue != m {
		t.Fatalf("lue %+v, %v", lue, err)
	}
}

// Le portail transporte les annonces : il ne peut ni en créer, ni en modifier.
func TestAnnonceFalsifieeRefusee(t *testing.T) {
	c := code(t)
	m, _ := machine(t, 2, "192.168.1.20:51820")
	bonne := annoncer(t, c, m)
	corps, sceau, _ := strings.Cut(bonne, ".")
	clair, _ := base64.RawURLEncoding.DecodeString(corps)
	autreAdresse := base64.RawURLEncoding.EncodeToString(bytes.ReplaceAll(clair, []byte("192.168.1.20"), []byte("192.168.1.66")))

	faux := map[string]string{
		"autre code":        annoncer(t, code(t), m),
		"adresse modifiée":  autreAdresse + "." + sceau,
		"sans sceau":        corps,
		"sceau vide":        corps + ".",
		"sceau tronqué":     bonne[:len(bonne)-4],
		"vide":              "",
		"trop longue":       strings.Repeat("A", tailleAnnonceMax+1),
		"sceau d'une autre": corps + "." + strings.Split(annoncer(t, c, Machine{3, "x", m.Adresse, m.Cle, 1}), ".")[1],
	}
	for nom, a := range faux {
		if _, err := c.Verifier(a); !errors.Is(err, ErrAnnonceRefusee) {
			t.Errorf("%s : %v", nom, err)
		}
	}
}

func TestAnnonceHorsDeLaPME(t *testing.T) {
	c := code(t)
	for _, adresse := range []string{"8.8.8.8:51820", "[2001:db8::1]:51820", "[::ffff:8.8.8.8]:51820", "0.0.0.0:51820"} {
		m, _ := machine(t, 1, adresse)
		if _, err := c.Annoncer(m); !errors.Is(err, ErrAnnonceRefusee) {
			t.Errorf("%s acceptée", adresse)
		}
	}
	for _, adresse := range []string{"10.0.0.1:1", "172.16.3.4:51820", "100.64.0.6:51820", "[fd00::1]:51820"} {
		m, _ := machine(t, 1, adresse)
		if _, err := c.Annoncer(m); err != nil {
			t.Errorf("%s refusée : %v", adresse, err)
		}
	}
}

// ── Registre et numéros ─────────────────────────────────────────────────────

func TestRegistre(t *testing.T) {
	c := code(t)
	soi, _ := machine(t, 1, "10.0.0.1:51820")
	deux, _ := machine(t, 2, "10.0.0.2:51820")
	r := NouveauRegistre(c, soi.Cle)

	change, refus := r.Integrer([]string{annoncer(t, c, soi), annoncer(t, c, deux), "n'importe quoi"})
	if !change || len(refus) != 1 || len(r.Pairs()) != 1 {
		t.Fatalf("change=%v refus=%v pairs=%v", change, refus, r.Pairs())
	}
	// Le portail cesse de lister la machine : elle reste.
	if change, _ := r.Integrer(nil); change || len(r.Pairs()) != 1 {
		t.Error("machine retirée sur la foi du portail")
	}
	// Nouvelle adresse (DHCP), puis rejeu de l'ancienne annonce.
	bougee := deux
	bougee.Adresse, bougee.Revision = netip.MustParseAddrPort("10.0.0.9:51820"), 2
	r.Integrer([]string{annoncer(t, c, bougee)})
	if change, _ := r.Integrer([]string{annoncer(t, c, deux)}); change || r.Pairs()[0].Adresse != bougee.Adresse {
		t.Error("ancienne annonce rejouée avec succès")
	}
	// Ni changement de numéro, ni vol du numéro d'une autre.
	renumerotee := bougee
	renumerotee.Numero, renumerotee.Revision = 3, 3
	intruse, _ := machine(t, 2, "10.0.0.3:51820")
	if change, refus := r.Integrer([]string{annoncer(t, c, renumerotee), annoncer(t, c, intruse)}); change || len(refus) != 2 {
		t.Errorf("change=%v refus=%v", change, refus)
	}
	// L'état local se recharge à l'identique.
	copie := NouveauRegistre(c, soi.Cle)
	copie.Integrer(r.Annonces())
	if len(copie.Pairs()) != 1 || copie.Pairs()[0] != r.Pairs()[0] {
		t.Error("état local non rechargé")
	}
}

func TestChoisirNumero(t *testing.T) {
	c := code(t)
	a, _ := machine(t, 1, "10.0.0.1:51820")
	b, _ := machine(t, 2, "10.0.0.2:51820")
	soi, _ := machine(t, 2, "10.0.0.3:51820")
	la, lb, ls := annoncer(t, c, a), annoncer(t, c, b), annoncer(t, c, soi)

	for nom, cas := range map[string]struct {
		liste   []string
		attendu int
	}{
		"première machine":                   {nil, 1},
		"suivante":                           {[]string{la, lb}, 3},
		"numéro libre au milieu":             {[]string{lb}, 1},
		"redémarrage : numéro gardé":         {[]string{la, ls}, 2},
		"course gagnée : publiée avant":      {[]string{la, ls, lb}, 2},
		"course perdue : publiée après":      {[]string{la, lb, ls}, 3},
		"annonces d'un autre code : ignorée": {[]string{la, annoncer(t, code(t), b)}, 2},
	} {
		if n, err := choisirNumero(c, soi.Cle, cas.liste); err != nil || n != cas.attendu {
			t.Errorf("%s : %d, %v (attendu %d)", nom, n, err, cas.attendu)
		}
	}
	if a, e := trier(c, soi.Cle, []string{la, ls, annoncer(t, code(t), b)}); a != 1 || e != 1 {
		t.Errorf("tri : %d authentiques, %d étrangères", a, e)
	}
}

// ── Tunnel réel (WireGuard en espace utilisateur, boucle locale) ────────────

// portUDP réserve puis libère un port UDP de la boucle locale.
func portUDP(t testing.TB) string {
	t.Helper()
	c, err := net.ListenPacket("udp4", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer c.Close()
	return c.LocalAddr().String()
}

// serveurNomme répond son nom puis renvoie ce qu'il reçoit.
func serveurNomme(t testing.TB, nom string) string {
	t.Helper()
	l, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { l.Close() })
	go func() {
		for {
			c, err := l.Accept()
			if err != nil {
				return
			}
			go func() {
				defer c.Close()
				fmt.Fprintf(c, "%-8s", nom)
				io.Copy(c, c)
			}()
		}
	}()
	return l.Addr().String()
}

// demander joint un port local du maillage et rend le nom du serveur atteint,
// après avoir vérifié un aller-retour et la fin de flux.
func demander(adresse string, delai time.Duration) (string, error) {
	limite := time.Now().Add(delai)
	var derniere error
	for time.Now().Before(limite) {
		nom, err := func() (string, error) {
			c, err := net.DialTimeout("tcp", adresse, time.Second)
			if err != nil {
				return "", err
			}
			defer c.Close()
			c.SetDeadline(time.Now().Add(6 * time.Second))
			b := make([]byte, 8)
			if _, err := io.ReadFull(c, b); err != nil {
				return "", err
			}
			envoi := bytes.Repeat([]byte("amane"), 50_000)
			go func() { c.Write(envoi); c.(*net.TCPConn).CloseWrite() }()
			recu, err := io.ReadAll(c)
			if err != nil {
				return "", err
			}
			if !bytes.Equal(recu, envoi) {
				return "", fmt.Errorf("%d octets rendus sur %d", len(recu), len(envoi))
			}
			return strings.TrimSpace(string(b)), nil
		}()
		if err == nil {
			return nom, nil
		}
		derniere = err
		time.Sleep(50 * time.Millisecond)
	}
	return "", derniere
}

type noeudTest struct {
	Machine
	cle    *ecdh.PrivateKey
	ecoute string
	tunnel *Tunnel
}

func (n *noeudTest) port(base, numero int) string {
	return net.JoinHostPort(n.ecoute, fmt.Sprint(base+numero))
}

// ouvrirTest démarre une « machine » : chaque machine a sa propre adresse de
// boucle locale, comme chacune a son propre réseau de conteneurs.
func ouvrirTest(t testing.TB, c Code, numero int, cible string) *noeudTest {
	t.Helper()
	m, k := machine(t, numero, portUDP(t))
	n := &noeudTest{Machine: m, cle: k, ecoute: fmt.Sprintf("127.0.0.%d", 10+numero)}
	if l, err := net.Listen("tcp", n.ecoute+":0"); err != nil {
		t.Skipf("adresse %s indisponible sur ce système", n.ecoute)
	} else {
		l.Close()
	}
	var err error
	n.tunnel, err = Ouvrir(c, k, m, []Service{{BasePostgreSQL, cible}}, n.ecoute, silencieux)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(n.tunnel.Fermer)
	return n
}

func TestTunnelTroisMachines(t *testing.T) {
	c := code(t)
	var noeuds []*noeudTest
	var machines []Machine
	for i := 1; i <= 3; i++ {
		n := ouvrirTest(t, c, i, serveurNomme(t, fmt.Sprintf("pg-%d", i)))
		noeuds, machines = append(noeuds, n), append(machines, n.Machine)
	}
	for _, n := range noeuds {
		if err := n.tunnel.Relier(machines); err != nil {
			t.Fatal(err)
		}
		if err := n.tunnel.Relier(machines); err != nil { // idempotent
			t.Fatal(err)
		}
	}
	// La même adresse désigne la même machine, vue de partout.
	for _, n := range noeuds {
		for _, vers := range machines {
			nom, err := demander(n.port(BasePostgreSQL, vers.Numero), 20*time.Second)
			if err != nil || nom != fmt.Sprintf("pg-%d", vers.Numero) {
				t.Errorf("de %s vers %s : %q, %v", n.Nom, vers.Nom, nom, err)
			}
		}
	}
}

// Une machine qui ne connaît pas le code, mais dont la clé publique se serait
// glissée dans la liste, n'ouvre pas de tunnel (clé prépartagée).
func TestTunnelIntrusSansLeCode(t *testing.T) {
	c := code(t)
	bon := ouvrirTest(t, c, 1, serveurNomme(t, "pg-1"))
	intrus := ouvrirTest(t, code(t), 2, serveurNomme(t, "pg-2"))
	if err := bon.tunnel.Relier([]Machine{intrus.Machine}); err != nil {
		t.Fatal(err)
	}
	if err := intrus.tunnel.Relier([]Machine{bon.Machine}); err != nil {
		t.Fatal(err)
	}
	if nom, err := demander(intrus.port(BasePostgreSQL, 1), 8*time.Second); err == nil {
		t.Fatalf("l'intrus a atteint %s", nom)
	}
}

// Machine redémarrée à une autre adresse : le tunnel se rétablit.
func TestTunnelChangementDAdresse(t *testing.T) {
	c := code(t)
	a := ouvrirTest(t, c, 1, serveurNomme(t, "pg-1"))
	b := ouvrirTest(t, c, 2, serveurNomme(t, "pg-2"))
	a.tunnel.Relier([]Machine{b.Machine})
	b.tunnel.Relier([]Machine{a.Machine})
	if _, err := demander(a.port(BasePostgreSQL, 2), 20*time.Second); err != nil {
		t.Fatal(err)
	}
	b.tunnel.Fermer()
	if nom, err := demander(a.port(BasePostgreSQL, 2), 500*time.Millisecond); err == nil {
		t.Fatalf("machine arrêtée encore jointe : %s", nom)
	}
	b.Adresse, b.Revision = netip.MustParseAddrPort(portUDP(t)), 2
	tunnel, err := Ouvrir(c, b.cle, b.Machine, []Service{{BasePostgreSQL, serveurNomme(t, "pg-2bis")}}, b.ecoute, silencieux)
	if err != nil {
		t.Fatal(err)
	}
	defer tunnel.Fermer()
	tunnel.Relier([]Machine{a.Machine})
	if err := a.tunnel.Relier([]Machine{b.Machine}); err != nil {
		t.Fatal(err)
	}
	debut := time.Now()
	nom, err := demander(a.port(BasePostgreSQL, 2), 40*time.Second)
	if err != nil || nom != "pg-2bis" {
		t.Fatalf("%q, %v", nom, err)
	}
	t.Logf("rétabli en %v", time.Since(debut).Round(time.Millisecond))
}

// Une machine s'éteint sans rien fermer. Le service qu'elle avait joint ici doit
// le voir aussitôt : c'est ainsi que PostgreSQL cesse d'attendre une réplique
// synchrone disparue (écritures bloquées 18 à 20 s au banc du 2026-12-03).
func TestMachinePerdueCoupeSesConnexionsEntrantes(t *testing.T) {
	l, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer l.Close()
	arrivees := make(chan net.Conn, 1)
	go func() {
		for {
			c, err := l.Accept()
			if err != nil {
				return
			}
			fmt.Fprintf(c, "%-8s", "pg-1")
			arrivees <- c
		}
	}()
	c := code(t)
	a := ouvrirTest(t, c, 1, l.Addr().String())
	b := ouvrirTest(t, c, 2, serveurNomme(t, "pg-2"))
	a.tunnel.Relier([]Machine{b.Machine})
	b.tunnel.Relier([]Machine{a.Machine})
	ouvrirConnexion(t, b.port(BasePostgreSQL, 1))
	replique := <-arrivees
	defer replique.Close()
	locale := ouvrirConnexion(t, a.port(BasePostgreSQL, 1))
	parLocale := <-arrivees
	defer parLocale.Close()

	// Muette plus longtemps que le délai de perte, mais vivante : rien n'est coupé.
	replique.SetReadDeadline(time.Now().Add(silencePerdue + 2*time.Second))
	if _, err := replique.Read(make([]byte, 1)); !errors.Is(err, os.ErrDeadlineExceeded) {
		t.Fatalf("connexion au repos coupée : %v", err)
	}

	b.tunnel.appareil.Down() // plus un paquet ne sort : ni FIN, ni RST
	debut := time.Now()
	replique.SetReadDeadline(debut.Add(15 * time.Second))
	if _, err := replique.Read(make([]byte, 1)); err == nil || errors.Is(err, os.ErrDeadlineExceeded) {
		t.Fatalf("connexion de la machine perdue encore ouverte : %v", err)
	}
	t.Logf("coupée en %v", time.Since(debut).Round(time.Millisecond))
	go io.Copy(parLocale, parLocale)
	if err := echo(locale); err != nil {
		t.Errorf("connexion d'un conteneur d'ici coupée aussi : %v", err)
	}
}

func TestTunnelRefuseUneConfigurationIncoherente(t *testing.T) {
	c := code(t)
	m, k := machine(t, 1, "127.0.0.1:51999")
	if _, err := Ouvrir(c, clePrivee(t), m, nil, "", silencieux); err == nil {
		t.Error("clé privée d'une autre machine acceptée")
	}
	m.Numero = 0
	if _, err := Ouvrir(c, k, m, nil, "", silencieux); !errors.Is(err, ErrAnnonceRefusee) {
		t.Errorf("numéro 0 : %v", err)
	}
}

func TestFermerCoupeLesConnexions(t *testing.T) {
	n := ouvrirTest(t, code(t), 1, serveurNomme(t, "pg-1"))
	c, err := net.Dial("tcp", n.port(BasePostgreSQL, 1))
	if err != nil {
		t.Fatal(err)
	}
	defer c.Close()
	io.ReadFull(c, make([]byte, 8))
	fini := make(chan struct{})
	go func() { n.tunnel.Fermer(); close(fini) }()
	select {
	case <-fini:
	case <-time.After(5 * time.Second):
		t.Fatal("Fermer bloque sur une connexion ouverte")
	}
	c.SetReadDeadline(time.Now().Add(2 * time.Second))
	if _, err := c.Read(make([]byte, 1)); err == nil || errors.Is(err, context.DeadlineExceeded) {
		t.Errorf("connexion encore ouverte : %v", err)
	}
}

func ouvrirConnexion(t testing.TB, adresse string) net.Conn {
	t.Helper()
	c, err := net.Dial("tcp", adresse)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { c.Close() })
	c.SetDeadline(time.Now().Add(20 * time.Second))
	if _, err := io.ReadFull(c, make([]byte, 8)); err != nil {
		t.Fatal(err)
	}
	return c
}

func echo(c net.Conn) error {
	if _, err := c.Write([]byte("x")); err != nil {
		return err
	}
	_, err := io.ReadFull(c, make([]byte, 1))
	return err
}
