package supervisor

import (
	"context"
	"encoding/json"
	"io"
	"log/slog"
	"net"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func quietLogger() *slog.Logger { return slog.New(slog.NewTextHandler(io.Discard, nil)) }

// TestProbePatroni : parsing de GET /patroni (primary sync / replica sync / down).
func TestProbePatroni(t *testing.T) {
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/patroni" {
			w.Header().Set("Content-Type", "application/json")
			json.NewEncoder(w).Encode(map[string]any{"role": "replica", "sync_standby": true})
			return
		}
		w.WriteHeader(http.StatusNotFound)
	}))
	defer ts.Close()

	cfg := Config{Scope: "amane", Nodes: []Node{{Name: "n1", PatroniURL: ts.URL}}}
	cfg.Defaults()
	s := New(cfg, quietLogger())
	st, ok := s.probePatroni(context.Background(), &cfg.Nodes[0])
	if !ok {
		t.Fatal("réplica joignable devrait être rapporté ok")
	}
	if st.Role != "replica" {
		t.Fatalf("parsing Patroni incorrect: %+v", st)
	}

	// nœud qui refuse la connexion → down
	down := Node{Name: "down", PatroniURL: "http://127.0.0.1:1"}
	if _, ok := s.probePatroni(context.Background(), &down); ok {
		t.Fatal("nœud injoignable doit être rapporté down")
	}
}

// TestBattementLocal : un Patroni figé (port ouvert, pas de réponse) garde son
// battement pendant RestGrace ; un port fermé le perd immédiatement.
func TestBattementLocal(t *testing.T) {
	ln, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	n := Node{Name: "n1", PatroniURL: "http://" + ln.Addr().String()}
	s := New(Config{Nodes: []Node{n}}, quietLogger())
	ctx, t0 := context.Background(), time.Now()
	if _, vivant := s.battementLocal(ctx, &n, patroniStatus{muet: true}, false, t0); vivant {
		t.Fatal("un nœud jamais vu vivant ne doit pas battre")
	}
	s.battementLocal(ctx, &n, patroniStatus{Role: "primary"}, true, t0)
	if st, vivant := s.battementLocal(ctx, &n, patroniStatus{muet: true}, false, t0.Add(2*time.Second)); !vivant || st.Role != "primary" {
		t.Fatalf("figé depuis 2 s : battement primary attendu, obtenu %v %+v", vivant, st)
	}
	if _, vivant := s.battementLocal(ctx, &n, patroniStatus{muet: true}, false, t0.Add(s.cfg.RestGrace+time.Second)); vivant {
		t.Fatal("figé au-delà de RestGrace : le battement doit cesser")
	}
	if _, vivant := s.battementLocal(ctx, &n, patroniStatus{}, false, t0.Add(time.Second)); vivant {
		t.Fatal("erreur HTTP : le battement doit cesser immédiatement")
	}
	ln.Close()
	if _, vivant := s.battementLocal(ctx, &n, patroniStatus{muet: true}, false, t0.Add(time.Second)); vivant {
		t.Fatal("port fermé : le battement doit cesser immédiatement")
	}
}

// TestForceFailover : POST /failover correct (candidate, PAS de leader — sinon
// Patroni le traite comme switchover) et gestion des refus (503 → erreur).
func TestForceFailover(t *testing.T) {
	var got map[string]any
	accepted := make(chan struct{}, 1)
	ts := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodPost || r.URL.Path != "/failover" {
			w.WriteHeader(http.StatusMethodNotAllowed)
			return
		}
		if v := r.URL.Query().Get("force"); v != "true" {
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		json.NewDecoder(r.Body).Decode(&got)
		accepted <- struct{}{}
		w.WriteHeader(http.StatusOK)
		json.NewEncoder(w).Encode(map[string]any{"changed": true})
	}))
	defer ts.Close()

	cfg := Config{Scope: "amane", Nodes: []Node{{Name: "n1", PatroniURL: ts.URL}}}
	cfg.Defaults()
	s := New(cfg, quietLogger())
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()

	if err := s.forceFailover(ctx, &cfg.Nodes[0], "primary", "standby"); err != nil {
		t.Fatalf("failover refusé à tort: %v", err)
	}
	select {
	case <-accepted:
	case <-time.After(2 * time.Second):
		t.Fatal("POST /failover jamais reçu")
	}
	if got["candidate"] != "standby" {
		t.Fatalf("payload failover incorrect: %+v", got)
	}
	if _, hasLeader := got["leader"]; hasLeader {
		t.Fatalf("leader ne doit pas être transmis (sinon switchover): %+v", got)
	}

	// refus : serveur répond 503 → erreur propagée
	refuse := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(http.StatusServiceUnavailable)
		io.WriteString(w, "no way")
	}))
	defer refuse.Close()
	cfg2 := Config{Scope: "amane", Nodes: []Node{{Name: "n1", PatroniURL: refuse.URL}}}
	cfg2.Defaults()
	s2 := New(cfg2, quietLogger())
	if err := s2.forceFailover(context.Background(), &cfg2.Nodes[0], "a", "b"); err == nil ||
		!strings.Contains(err.Error(), "503") {
		t.Fatalf("un refus 503 doit remonter en erreur: %v", err)
	}
}
