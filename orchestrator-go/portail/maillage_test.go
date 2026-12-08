package portail

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/amane/orchestrator-go/maillage"
)

var _ maillage.Boite = BoiteMaillage{}

func TestBoiteMaillage(t *testing.T) {
	var liste []string
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.String() != "/api/devices/maillage/" || r.Header.Get("Authorization") != "Bearer jeton-1" {
			http.Error(w, "refusé", http.StatusForbidden)
			return
		}
		if r.Method == http.MethodPost {
			var c struct{ Cle, Annonce string }
			if json.NewDecoder(r.Body).Decode(&c) != nil || c.Cle != "cle-a" {
				http.Error(w, "corps", http.StatusBadRequest)
				return
			}
			liste = append(liste, c.Annonce)
		}
		json.NewEncoder(w).Encode(map[string]any{"annonces": liste})
	}))
	defer srv.Close()
	b := BoiteMaillage{Nouveau(srv.URL+"/", "jeton-1")}
	if l, err := b.Lister(context.Background()); err != nil || len(l) != 0 {
		t.Fatalf("%v, %v", l, err)
	}
	if l, err := b.Publier(context.Background(), "cle-a", "annonce-a"); err != nil || len(l) != 1 || l[0] != "annonce-a" {
		t.Fatalf("%v, %v", l, err)
	}
	if _, err := (BoiteMaillage{Nouveau(srv.URL, "autre")}).Lister(context.Background()); err == nil {
		t.Fatal("refus du portail ignoré")
	}
}
