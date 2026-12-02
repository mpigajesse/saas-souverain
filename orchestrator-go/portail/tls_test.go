package portail

import (
	"context"
	"encoding/base64"
	"encoding/pem"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// portailTLS démarre un vrai serveur HTTPS de test et écrit sa CA en PEM.
func portailTLS(t *testing.T) (*httptest.Server, string) {
	t.Helper()
	srv := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Write([]byte(`{"active_nodes": [{"node_addr": "192.168.1.10:9001"}]}`))
	}))
	t.Cleanup(srv.Close)
	ca := filepath.Join(t.TempDir(), "amane-ca.pem")
	bloc := pem.EncodeToMemory(&pem.Block{Type: "CERTIFICATE", Bytes: srv.Certificate().Raw})
	if err := os.WriteFile(ca, bloc, 0o600); err != nil {
		t.Fatal(err)
	}
	return srv, ca
}

func TestPortailHTTPSAvecLaCADeLEditeur(t *testing.T) {
	srv, ca := portailTLS(t)
	t.Setenv(VariableCA, ca)
	ips, err := Nouveau(srv.URL, "jeton-1").Pairs(context.Background(), "")
	if err != nil || len(ips) != 1 {
		t.Fatalf("HTTPS avec la CA de l'éditeur : %v, %v", ips, err)
	}
}

func TestPortailHTTPSSansLaCARefuse(t *testing.T) {
	srv, _ := portailTLS(t)
	t.Setenv(VariableCA, "")
	_, err := Nouveau(srv.URL, "jeton-1").Pairs(context.Background(), "")
	if err == nil || !strings.Contains(err.Error(), "certificate") {
		t.Fatalf("un certificat d'une CA inconnue doit être refusé, obtenu : %v", err)
	}
}

func TestPortailCAIllisibleRefuseSansRepli(t *testing.T) {
	srv, _ := portailTLS(t)
	t.Setenv(VariableCA, filepath.Join(t.TempDir(), "absente.pem"))
	_, err := Nouveau(srv.URL, "jeton-1").Pairs(context.Background(), "")
	if err == nil || !strings.Contains(err.Error(), VariableCA) {
		t.Fatalf("CA illisible : erreur nommant %s attendue, obtenu : %v", VariableCA, err)
	}
	vide := filepath.Join(t.TempDir(), "vide.pem")
	os.WriteFile(vide, []byte("pas un certificat"), 0o600)
	t.Setenv(VariableCA, vide)
	if _, err := Nouveau(srv.URL, "jeton-1").Pairs(context.Background(), ""); err == nil || !strings.Contains(err.Error(), "aucun certificat") {
		t.Fatalf("PEM sans certificat : erreur attendue, obtenu : %v", err)
	}
}

func TestPortailHTTPSAvecLaCAEnBase64(t *testing.T) {
	srv, ca := portailTLS(t)
	contenu, err := os.ReadFile(ca)
	if err != nil {
		t.Fatal(err)
	}
	t.Setenv(VariableCA, "")
	t.Setenv(VariableCAB64, base64.StdEncoding.EncodeToString(contenu))
	if ips, err := Nouveau(srv.URL, "jeton-1").Pairs(context.Background(), ""); err != nil || len(ips) != 1 {
		t.Fatalf("HTTPS avec la CA en base64 : %v, %v", ips, err)
	}
	t.Setenv(VariableCAB64, "pas du base64 !")
	if _, err := Nouveau(srv.URL, "jeton-1").Pairs(context.Background(), ""); err == nil || !strings.Contains(err.Error(), VariableCAB64) {
		t.Fatalf("base64 invalide : erreur nommant %s attendue, obtenu : %v", VariableCAB64, err)
	}
	t.Setenv(VariableCAB64, base64.StdEncoding.EncodeToString([]byte("pas un certificat")))
	if _, err := Nouveau(srv.URL, "jeton-1").Pairs(context.Background(), ""); err == nil || !strings.Contains(err.Error(), "aucun certificat") {
		t.Fatalf("PEM sans certificat : erreur attendue, obtenu : %v", err)
	}
}
