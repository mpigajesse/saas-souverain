package portail

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func portailFactice(t *testing.T, statut int, corps string) *Client {
	t.Helper()
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		w.WriteHeader(statut)
		w.Write([]byte(corps))
	}))
	t.Cleanup(srv.Close)
	return Nouveau(srv.URL, "jeton-1")
}

func TestAmorcerTransmetLaMachineEtLitLaDecision(t *testing.T) {
	var recu map[string]string
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodPost || r.URL.String() != "/api/devices/amorcage/" || r.Header.Get("Authorization") != "Bearer jeton-1" {
			t.Errorf("requête inattendue : %s %s", r.Method, r.URL)
		}
		json.NewDecoder(r.Body).Decode(&recu)
		w.Write([]byte(`{"action": "rejoindre", "pairs": ["192.168.1.10"], "premier_serveur": false}`))
	}))
	defer srv.Close()
	d, err := Nouveau(srv.URL, "jeton-1").Amorcer(context.Background(), "192.168.1.11", "poste-b", "serveur")
	if err != nil || d.Action != ActionRejoindre || len(d.Pairs) != 1 || d.Pairs[0] != "192.168.1.10" || d.PremierServeur {
		t.Fatalf("décision inattendue : %+v, %v", d, err)
	}
	if recu["adresse"] != "192.168.1.11" || recu["hostname"] != "poste-b" || recu["node_kind"] != "serveur" {
		t.Fatalf("machine mal décrite : %v", recu)
	}
}

func TestAmorcerRefusDefinitifAvecSonMotif(t *testing.T) {
	c := portailFactice(t, 403, `{"status": "refused", "reason": "licence_exceeded", "message": "Nombre maximum de postes atteint (2/2)."}`)
	_, err := c.Amorcer(context.Background(), "192.168.1.12", "c", "serveur")
	if !errors.Is(err, ErrRefus) || !strings.Contains(err.Error(), "2/2") {
		t.Fatalf("refus avec motif attendu, reçu %v", err)
	}
}

func TestAmorcerAncienPortail(t *testing.T) {
	// Un portail antérieur à ADR-012 prend l'URL pour la fiche d'une machine,
	// réservée à l'éditeur : 403 sans motif.
	for statut, corps := range map[int]string{
		403: `{"detail":"Authentication credentials were not provided."}`,
		404: `absent`,
		405: `{"detail":"Method \"POST\" not allowed."}`,
	} {
		if _, err := portailFactice(t, statut, corps).Amorcer(context.Background(), "192.168.1.10", "a", "serveur"); !errors.Is(err, ErrSansAmorcage) {
			t.Errorf("statut %d : ErrSansAmorcage attendu, reçu %v", statut, err)
		}
	}
}

func TestAmorcerReponseIncompriseJamaisSuivie(t *testing.T) {
	for _, corps := range []string{`{}`, `{"action": "autre"}`, `{"action": "rejoindre", "pairs": []}`, `<html>`} {
		_, err := portailFactice(t, 200, corps).Amorcer(context.Background(), "192.168.1.10", "a", "serveur")
		if err == nil || errors.Is(err, ErrSansAmorcage) || errors.Is(err, ErrRefus) {
			t.Errorf("%s : erreur réessayable attendue, reçu %v", corps, err)
		}
	}
	if _, err := portailFactice(t, 503, "maintenance").Amorcer(context.Background(), "192.168.1.10", "a", "serveur"); err == nil || errors.Is(err, ErrSansAmorcage) {
		t.Errorf("503 : erreur réessayable attendue, reçu %v", err)
	}
}
