package main

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/amane/orchestrator-go/maillage"
)

// portailMaillage reproduit /api/devices/maillage/ : une annonce modifiée passe
// en fin de liste.
func portailMaillage(t *testing.T) *httptest.Server {
	var mu sync.Mutex
	type ligne struct{ Cle, Annonce string }
	var lignes []ligne
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		mu.Lock()
		defer mu.Unlock()
		if r.Method == http.MethodPost {
			var l ligne
			if err := json.NewDecoder(r.Body).Decode(&l); err != nil {
				http.Error(w, "corps", http.StatusBadRequest)
				return
			}
			if !slices.Contains(lignes, l) {
				lignes = append(slices.DeleteFunc(lignes, func(x ligne) bool { return x.Cle == l.Cle }), l)
			}
		}
		annonces := []string{}
		for _, l := range lignes {
			annonces = append(annonces, l.Annonce)
		}
		json.NewEncoder(w).Encode(map[string]any{"annonces": annonces})
	}))
	t.Cleanup(srv.Close)
	return srv
}

type machineMaillage struct {
	prive, public, ecoute string
	args                  []string
}

func nouvelleMachine(t *testing.T, portail, nom, ecoute, etcd string) machineMaillage {
	t.Helper()
	l, err := net.ListenPacket("udp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	_, port, _ := net.SplitHostPort(l.LocalAddr().String())
	l.Close()
	m := machineMaillage{prive: t.TempDir(), public: t.TempDir(), ecoute: ecoute}
	m.args = []string{"-nom", nom, "-ip", "127.0.0.1", "-port", port, "-portail", portail, "-jeton", "jeton-1",
		"-dossier-prive", m.prive, "-dossier-public", m.public, "-ecoute", ecoute, "-etcd", etcd, "-periode", "100ms"}
	return m
}

func (m machineMaillage) commande(t *testing.T, entree string, args ...string) (int, string) {
	t.Helper()
	var sortie bytes.Buffer
	code := lancerMaillage(context.Background(), append([]string{"-dossier-prive", m.prive}, args...), strings.NewReader(entree), &sortie)
	return code, strings.TrimSpace(sortie.String())
}

func (m machineMaillage) demarrer(t *testing.T) {
	t.Helper()
	ctx, stop := context.WithCancel(context.Background())
	fini := make(chan int, 1)
	go func() { fini <- lancerMaillage(ctx, m.args, strings.NewReader(""), io.Discard) }()
	t.Cleanup(func() {
		stop()
		if code := <-fini; code != 0 {
			t.Errorf("arrêt avec le code %d", code)
		}
	})
	jusqua(t, "maillage prêt", func() bool {
		_, err := os.Stat(filepath.Join(m.public, "membres.json"))
		return err == nil
	})
}

func jusqua(t *testing.T, quoi string, f func() bool) {
	t.Helper()
	for limite := time.Now().Add(30 * time.Second); !f(); time.Sleep(50 * time.Millisecond) {
		if time.Now().After(limite) {
			t.Fatalf("délai dépassé : %s", quoi)
		}
	}
}

func TestMaillageDeuxMachines(t *testing.T) {
	etcd, err := net.Listen("tcp", "127.0.0.21:2379")
	if err != nil {
		t.Skipf("adresses de boucle locale indisponibles : %v", err)
	}
	defer etcd.Close()
	go func() {
		for {
			c, err := etcd.Accept()
			if err != nil {
				return
			}
			io.WriteString(c, "etcd-1")
			c.Close()
		}
	}()
	srv := portailMaillage(t)
	une := nouvelleMachine(t, srv.URL, "pme-1", "127.0.0.31", "127.0.0.21")
	deux := nouvelleMachine(t, srv.URL, "pme-2", "127.0.0.32", "127.0.0.22")

	if code, _ := une.commande(t, "", "-enrolee"); code != 1 {
		t.Errorf("enrôlée avant l'enrôlement : %d", code)
	}
	if code, _ := une.commande(t, "", "-afficher-code"); code != 1 {
		t.Errorf("affichage avant l'enrôlement : %d", code)
	}
	une.demarrer(t)
	statut, code := une.commande(t, "", "-afficher-code")
	if statut != 0 || len(code) != 29 {
		t.Fatalf("code de cluster : %d, %d caractères", statut, len(code))
	}

	// Sans le code, ou avec un code mal recopié : refus net, rien d'attendu.
	if s := lancerMaillage(context.Background(), deux.args, strings.NewReader(""), io.Discard); s != codeErreurDefinitive {
		t.Fatalf("sans code : %d", s)
	}
	if s, _ := deux.commande(t, code[:28], "-enregistrer-code"); s != codeErreurDefinitive {
		t.Fatalf("code tronqué : %d", s)
	}
	// Bien formé mais d'un autre cluster : refusé, et l'installeur relancé le
	// redemandera (la machine n'est pas enrôlée).
	autre, err := maillage.NouveauCode()
	if err != nil {
		t.Fatal(err)
	}
	if s, _ := deux.commande(t, autre.Afficher(), "-enregistrer-code"); s != 0 {
		t.Fatalf("code bien formé refusé à la saisie : %d", s)
	}
	if s := lancerMaillage(context.Background(), deux.args, strings.NewReader(""), io.Discard); s != codeErreurDefinitive {
		t.Fatalf("code d'un autre cluster : %d", s)
	}
	if s, _ := deux.commande(t, "", "-enrolee"); s != 1 {
		t.Fatalf("enrôlée avec un code faux : %d", s)
	}
	if s, _ := deux.commande(t, strings.ToLower(code)+"\n", "-enregistrer-code"); s != 0 {
		t.Fatalf("bon code refusé : %d", s)
	}
	deux.demarrer(t)

	if s, _ := deux.commande(t, "", "-enrolee"); s != 0 {
		t.Errorf("enrôlée : %d", s)
	}
	jusqua(t, "etcd de la machine 1 vu de la machine 2", func() bool {
		c, err := net.DialTimeout("tcp", "127.0.0.32:21001", time.Second)
		if err != nil {
			return false
		}
		defer c.Close()
		c.SetDeadline(time.Now().Add(6 * time.Second))
		b, _ := io.ReadAll(c)
		return string(b) == "etcd-1"
	})

	// L'amorçage d'etcd ne connaît que les adresses du tunnel.
	args, config := argsInit(t, "-maillage", une.public, "-nouveau-cluster")
	if s := cmdInit(args); s != 0 {
		t.Fatalf("init : %d", s)
	}
	b, err := os.ReadFile(config)
	if err != nil || strings.Contains(string(b), "192.168.1.10") || !strings.Contains(string(b), "'http://amane-maillage:22001'") {
		t.Fatalf("%v\n%s", err, b)
	}
	if s := cmdInit([]string{"-nom", "x", "-ip", "10.0.0.1", "-maillage", t.TempDir()}); s != 1 {
		t.Errorf("init sans maillage prêt : %d", s)
	}
}

func TestMaillageAdresseInvalide(t *testing.T) {
	m := nouvelleMachine(t, "http://127.0.0.1:1", "pme-1", "127.0.0.31", "e")
	for i, a := range m.args {
		if a == "-ip" {
			m.args[i+1] = "pas-une-ip"
		}
	}
	if s := lancerMaillage(context.Background(), m.args, strings.NewReader(""), io.Discard); s != 2 {
		t.Errorf("%d", s)
	}
}
