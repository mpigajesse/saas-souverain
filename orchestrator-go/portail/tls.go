package portail

import (
	"crypto/tls"
	"crypto/x509"
	"encoding/base64"
	"fmt"
	"net/http"
	"os"
	"strings"
	"time"
)

// VariableCA désigne le fichier PEM de l'autorité de certification de
// l'éditeur (S3, décision du 2026-12-02 : CA interne, pas de domaine public).
// L'installeur le dépose ; il s'ajoute aux racines du système.
const VariableCA = "AMANE_CA_FILE"

// VariableCAB64 porte le même certificat en PEM encodé base64, posé par la
// pile (S3b) : un certificat public, sans montage de fichier.
const VariableCAB64 = "AMANE_CA_PEM_B64"

// clientHTTP renvoie le client du portail. Si AMANE_CA_FILE est défini mais
// illisible ou sans certificat, chaque requête échoue avec ce motif : jamais
// de repli silencieux sans la CA.
func clientHTTP(delai time.Duration) *http.Client {
	tr, err := transportAvecCA(os.Getenv(VariableCA))
	if err == nil && strings.TrimSpace(os.Getenv(VariableCA)) == "" {
		tr, err = transportAvecCAB64(os.Getenv(VariableCAB64))
	}
	if err != nil {
		return &http.Client{Timeout: delai, Transport: transportEnErreur{err}}
	}
	return &http.Client{Timeout: delai, Transport: tr}
}

func transportAvecCA(chemin string) (http.RoundTripper, error) {
	chemin = strings.TrimSpace(chemin)
	if chemin == "" {
		return http.DefaultTransport, nil
	}
	pem, err := os.ReadFile(chemin) // #nosec G703 -- chemin fixé par la pile (AMANE_CA_FILE, posé par l'installeur), jamais par un client distant
	if err != nil {
		return nil, fmt.Errorf("%s : lecture de %s : %w", VariableCA, chemin, err)
	}
	return transportAvecPEM(pem, fmt.Sprintf("%s (%s)", VariableCA, chemin))
}

func transportAvecCAB64(b64 string) (http.RoundTripper, error) {
	b64 = strings.TrimSpace(b64)
	if b64 == "" {
		return http.DefaultTransport, nil
	}
	pem, err := base64.StdEncoding.DecodeString(b64)
	if err != nil {
		return nil, fmt.Errorf("%s : base64 invalide : %w", VariableCAB64, err)
	}
	return transportAvecPEM(pem, VariableCAB64)
}

func transportAvecPEM(pem []byte, origine string) (http.RoundTripper, error) {
	racines, err := x509.SystemCertPool()
	if err != nil || racines == nil {
		racines = x509.NewCertPool()
	}
	if !racines.AppendCertsFromPEM(pem) {
		return nil, fmt.Errorf("%s : aucun certificat", origine)
	}
	tr := http.DefaultTransport.(*http.Transport).Clone()
	tr.TLSClientConfig = &tls.Config{RootCAs: racines, MinVersion: tls.VersionTLS12}
	return tr, nil
}

type transportEnErreur struct{ err error }

func (t transportEnErreur) RoundTrip(*http.Request) (*http.Response, error) { return nil, t.err }
