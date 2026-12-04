package maillage

import (
	"context"
	"errors"
	"fmt"
	"io"
	"net"
	"net/netip"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"testing"
	"time"
)

// fauxPortail reproduit la boîte aux lettres : une annonce modifiée passe en
// fin de liste.
type fauxPortail struct {
	mu     sync.Mutex
	cles   []string
	corps  map[string]string
	panne  error
	envois int
}

func (p *fauxPortail) liste() []string {
	var out []string
	for _, c := range p.cles {
		out = append(out, p.corps[c])
	}
	return out
}

func (p *fauxPortail) Lister(context.Context) ([]string, error) {
	p.mu.Lock()
	defer p.mu.Unlock()
	return p.liste(), p.panne
}

func (p *fauxPortail) Publier(_ context.Context, cle, annonce string) ([]string, error) {
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.panne != nil {
		return nil, p.panne
	}
	p.envois++
	if p.corps == nil {
		p.corps = map[string]string{}
	}
	if p.corps[cle] != annonce {
		for i, c := range p.cles {
			if c == cle {
				p.cles = append(p.cles[:i:i], p.cles[i+1:]...)
				break
			}
		}
		p.cles, p.corps[cle] = append(p.cles, cle), annonce
	}
	return p.liste(), nil
}

func charger(t testing.TB, dossier string) *Local {
	t.Helper()
	l, err := Charger(dossier)
	if err != nil {
		t.Fatal(err)
	}
	return l
}

func ip(n int) netip.AddrPort { return netip.MustParseAddrPort(fmt.Sprintf("192.168.1.%d:51820", n)) }

func enroler(l *Local, p Boite, n int) error {
	return l.Enroler(context.Background(), p, fmt.Sprintf("pme-%d", n), ip(n), false)
}

// installerPremiere enrôle la première machine et rend le code affiché.
func installerPremiere(t testing.TB, p Boite) (*Local, Code) {
	t.Helper()
	l := charger(t, t.TempDir())
	if err := enroler(l, p, 1); err != nil {
		t.Fatal(err)
	}
	c, ok := l.Code()
	if !ok || l.Soi.Numero != 1 {
		t.Fatalf("première machine : code=%v numéro=%d", ok, l.Soi.Numero)
	}
	return l, c
}

func TestEnrolementTroisMachines(t *testing.T) {
	p := &fauxPortail{}
	une, c := installerPremiere(t, p)
	machines := []*Local{une}
	for n := 2; n <= 3; n++ {
		l := charger(t, t.TempDir())
		if err := enroler(l, p, n); !errors.Is(err, ErrCodeRequis) {
			t.Fatalf("sans code : %v", err)
		}
		if err := l.PoserCode(c); err != nil {
			t.Fatal(err)
		}
		if err := enroler(l, p, n); err != nil || l.Soi.Numero != n {
			t.Fatalf("machine %d : numéro %d, %v", n, l.Soi.Numero, err)
		}
		machines = append(machines, l)
	}
	for _, l := range machines {
		if _, refus, err := l.Synchroniser(context.Background(), p); err != nil || len(refus) > 0 || len(l.Registre.Pairs()) != 2 {
			t.Errorf("%s : %v, %v, pairs %v", l.Soi.Nom, err, refus, l.Registre.Pairs())
		}
	}
	// Rien à republier ensuite.
	envois := p.envois
	une.Synchroniser(context.Background(), p)
	if p.envois != envois {
		t.Error("annonce republiée sans raison")
	}
}

func TestEnrolementCodeFaux(t *testing.T) {
	p := &fauxPortail{}
	installerPremiere(t, p)
	l := charger(t, t.TempDir())
	l.PoserCode(code(t))
	if err := enroler(l, p, 2); !errors.Is(err, ErrCodeIncorrect) || !Definitive(err) {
		t.Fatalf("%v", err)
	}
	if len(p.cles) != 1 {
		t.Error("une machine au code faux s'est annoncée")
	}
}

// Un portail qui cache les machines existantes ne fait pas créer un second
// cluster à une machine à qui on a donné le code.
func TestPortailMenteurListeVide(t *testing.T) {
	_, c := installerPremiere(t, &fauxPortail{})
	l := charger(t, t.TempDir())
	l.PoserCode(c)
	if err := enroler(l, &fauxPortail{}, 2); !errors.Is(err, ErrCodeIncorrect) {
		t.Fatalf("%v", err)
	}
}

// Un portail qui glisse ses propres machines dans la liste n'entre pas.
func TestPortailMalveillantAjouteUneMachine(t *testing.T) {
	p := &fauxPortail{}
	une, _ := installerPremiere(t, p)
	espion, _ := machine(t, 2, "192.168.1.66:51820")
	p.Publier(context.Background(), espion.Cle.Texte(), annoncer(t, code(t), espion))
	change, refus, err := une.Synchroniser(context.Background(), p)
	if err != nil || change || len(refus) != 1 || len(une.Registre.Pairs()) != 0 {
		t.Fatalf("change=%v refus=%v err=%v", change, refus, err)
	}
}

func TestDeuxPremieresMachinesEnMemeTemps(t *testing.T) {
	p := &fauxPortail{}
	a, b := charger(t, t.TempDir()), charger(t, t.TempDir())
	// b lit une liste vide, puis a s'installe avant que b ne publie.
	course := &portailAvantPublier{fauxPortail: p, avant: func() {
		if err := enroler(a, p, 1); err != nil {
			t.Fatal(err)
		}
	}}
	if err := enroler(b, course, 2); !errors.Is(err, ErrCodeRequis) {
		t.Fatalf("second cluster créé : %v", err)
	}
	// Avec le code de la première, b rejoint.
	c, _ := a.Code()
	if err := b.PoserCode(c); err != nil {
		t.Fatal(err)
	}
	if err := enroler(b, p, 2); err != nil || b.Soi.Numero != 2 {
		t.Fatalf("numéro %d, %v", b.Soi.Numero, err)
	}
}

type portailAvantPublier struct {
	*fauxPortail
	avant func()
}

func (p *portailAvantPublier) Publier(ctx context.Context, cle, a string) ([]string, error) {
	if f := p.avant; f != nil {
		p.avant = nil
		f()
	}
	return p.fauxPortail.Publier(ctx, cle, a)
}

// Installations simultanées : jamais deux machines avec le même numéro, et
// toutes finissent par s'accepter.
func TestInstallationsSimultanees(t *testing.T) {
	for essai := 0; essai < 20; essai++ {
		p := &fauxPortail{}
		une, c := installerPremiere(t, p)
		machines := []*Local{une}
		var wg sync.WaitGroup
		for n := 2; n <= 9; n++ {
			l := charger(t, t.TempDir())
			l.PoserCode(c)
			machines = append(machines, l)
			wg.Add(1)
			go func() {
				defer wg.Done()
				if err := enroler(l, p, n); err != nil {
					t.Error(err)
				}
				une := l // les autres s'observent pendant les réservations
				une.Synchroniser(context.Background(), p)
			}()
		}
		wg.Wait()
		numeros := map[int]bool{}
		for _, l := range machines {
			if numeros[l.Soi.Numero] {
				t.Fatalf("numéro %d attribué deux fois", l.Soi.Numero)
			}
			numeros[l.Soi.Numero] = true
			if _, refus, err := l.Synchroniser(context.Background(), p); err != nil || len(refus) > 0 || len(l.Registre.Pairs()) != 8 {
				t.Fatalf("%s : %d pairs, refus %v, %v", l.Soi.Nom, len(l.Registre.Pairs()), refus, err)
			}
		}
	}
}

func TestRedemarrageSansPortail(t *testing.T) {
	p := &fauxPortail{}
	_, c := installerPremiere(t, p)
	dossier := t.TempDir()
	l := charger(t, dossier)
	l.PoserCode(c)
	if err := enroler(l, p, 2); err != nil {
		t.Fatal(err)
	}
	p.panne = errors.New("portail injoignable")
	l2 := charger(t, dossier)
	if err := enroler(l2, p, 2); err != nil || l2.Soi != l.Soi || len(l2.Registre.Pairs()) != 1 {
		t.Fatalf("état non repris : %+v, %v", l2.Soi, err)
	}
	// Nouvelle adresse : même numéro, révision suivante, republiée au retour.
	if err := enroler(l2, p, 7); err != nil || l2.Soi.Numero != 2 || l2.Soi.Revision != 2 {
		t.Fatalf("%+v, %v", l2.Soi, err)
	}
	p.panne = nil
	if _, _, err := l2.Synchroniser(context.Background(), p); err != nil {
		t.Fatal(err)
	}
	if m, err := c.Verifier(p.liste()[1]); err != nil || m.Adresse != ip(7) {
		t.Fatalf("%+v, %v", m, err)
	}
	if err := l2.PoserCode(code(t)); !errors.Is(err, ErrDejaEnrolee) {
		t.Errorf("code d'une machine enrôlée remplacé : %v", err)
	}
}

// Panne du portail en plein enrôlement : la reprise aboutit, même numéro.
func TestEnrolementInterrompu(t *testing.T) {
	p := &fauxPortail{}
	dossier := t.TempDir()
	l := charger(t, dossier)
	coupe := &portailAvantPublier{fauxPortail: p}
	coupe.avant = func() { p.panne = errors.New("coupure") }
	if err := enroler(l, coupe, 1); err == nil || Definitive(err) {
		t.Fatalf("%v", err)
	}
	p.panne = nil
	l = charger(t, dossier)
	if err := enroler(l, p, 1); err != nil || l.Soi.Numero != 1 {
		t.Fatalf("%+v, %v", l.Soi, err)
	}
}

func TestNouveauClusterApresPerteTotale(t *testing.T) {
	p := &fauxPortail{}
	installerPremiere(t, p)
	l := charger(t, t.TempDir())
	if err := l.Enroler(context.Background(), p, "neuve", ip(9), true); err != nil || l.Soi.Numero != 1 {
		t.Fatalf("%+v, %v", l.Soi, err)
	}
}

func TestSecretsHorsDuPortailEtDeLaVue(t *testing.T) {
	p := &fauxPortail{}
	dossier, public := t.TempDir(), t.TempDir()
	l := charger(t, dossier)
	if err := enroler(l, p, 1); err != nil {
		t.Fatal(err)
	}
	if err := l.Publier(public, "amane-maillage"); err != nil {
		t.Fatal(err)
	}
	cle, _ := os.ReadFile(filepath.Join(dossier, fichierCle))
	c, _ := l.Code()
	visible := strings.Join(p.liste(), "\n")
	for _, f := range []string{fichierVue, fichierEnv} {
		b, err := os.ReadFile(filepath.Join(public, f))
		if err != nil {
			t.Fatal(err)
		}
		visible += string(b)
	}
	if strings.Contains(visible, string(cle)) || strings.Contains(visible, c.Afficher()) {
		t.Fatal("secret visible hors du dossier privé")
	}
	if runtime.GOOS != "windows" {
		for _, f := range []string{fichierCle, fichierCode, fichierEtat} {
			if i, err := os.Stat(filepath.Join(dossier, f)); err != nil || i.Mode().Perm() != 0o600 {
				t.Errorf("%s : %v, %v", f, i.Mode(), err)
			}
		}
	}
	v, err := LireVue(public)
	if err != nil || v.Adresse(BaseEtcdPair, 1) != "amane-maillage:22001" {
		t.Errorf("%+v, %v", v, err)
	}
	if !strings.Contains(visible, "export PG_CONNECT_ADDRESS='amane-maillage:23001'") {
		t.Error("adresse de PostgreSQL absente")
	}
}

func TestEtatAltereRefuse(t *testing.T) {
	for _, f := range []string{fichierCle, fichierCode, fichierEtat} {
		dossier := t.TempDir()
		l := charger(t, dossier)
		if err := enroler(l, &fauxPortail{}, 1); err != nil {
			t.Fatal(err)
		}
		os.WriteFile(filepath.Join(dossier, f), []byte("altéré"), 0o600)
		if _, err := Charger(dossier); err == nil {
			t.Errorf("%s altéré accepté", f)
		}
	}
}

// ── Surveillance des machines silencieuses ──────────────────────────────────

// Machine éteinte brutalement : les connexions établies sont coupées en quelques
// secondes, les nouvelles refusées aussitôt, et tout reprend à son retour.
func TestMachinePerduePuisRevenue(t *testing.T) {
	c := code(t)
	for _, perdue := range []int{1, 2} { // celle qui interroge, puis celle qui répond
		t.Run(fmt.Sprintf("machine %d", perdue), func(t *testing.T) {
			noeuds := map[int]*noeudTest{}
			for n := 1; n <= 2; n++ {
				noeuds[n] = ouvrirTest(t, c, n, serveurNomme(t, fmt.Sprintf("pg-%d", n)))
			}
			morte, vivante := noeuds[perdue], noeuds[3-perdue]
			vivante.tunnel.Relier([]Machine{morte.Machine})
			morte.tunnel.Relier([]Machine{vivante.Machine})
			adresse := vivante.port(BasePostgreSQL, perdue)
			if _, err := demander(adresse, 20*time.Second); err != nil {
				t.Fatal(err)
			}
			conn := ouvrirConnexion(t, adresse)
			locale := ouvrirConnexion(t, vivante.port(BasePostgreSQL, 3-perdue))

			// Inactive mais vivante : rien n'est coupé.
			time.Sleep(silencePerdue + 3*periodeSurveillance)
			if err := echo(conn); err != nil {
				t.Fatalf("connexion saine coupée : %v", err)
			}

			// Arrêt sans un paquet d'adieu, comme une panne de courant.
			morte.tunnel.appareil.Close()
			debut := time.Now()
			if _, err := io.ReadFull(conn, make([]byte, 1)); err == nil {
				t.Fatal("donnée inattendue")
			}
			if d := time.Since(debut); d > silencePerdue+3*periodeSurveillance {
				t.Errorf("connexion coupée après %v", d)
			}
			debut = time.Now()
			if nouvelle, err := net.Dial("tcp", adresse); err == nil {
				nouvelle.SetReadDeadline(time.Now().Add(5 * time.Second))
				nouvelle.Read(make([]byte, 1))
				nouvelle.Close()
			}
			if d := time.Since(debut); d > time.Second {
				t.Errorf("nouvelle connexion refusée après %v", d)
			}
			if err := echo(locale); err != nil {
				t.Errorf("connexion locale coupée : %v", err)
			}

			// Redémarrage : même clé, même adresse, sessions oubliées. Aucune
			// donnée n'est envoyée par la machine revenue.
			revenue, err := Ouvrir(c, morte.cle, morte.Machine, []Service{{BasePostgreSQL, serveurNomme(t, "revenue")}}, "127.0.0.20", silencieux)
			if err != nil {
				t.Fatal(err)
			}
			t.Cleanup(revenue.Fermer)
			revenue.Relier([]Machine{vivante.Machine})
			debut = time.Now()
			nom, err := demander(adresse, 20*time.Second)
			if err != nil || nom != "revenue" {
				t.Fatalf("%q, %v", nom, err)
			}
			t.Logf("rejointe en %v", time.Since(debut).Round(time.Millisecond))
		})
	}
}
