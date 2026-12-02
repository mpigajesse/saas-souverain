package portail

import (
	"crypto/tls"
	"crypto/x509"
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

// clientHTTP renvoie le client du portail. Si AMANE_CA_FILE est défini mais
// illisible ou sans certificat, chaque requête échoue avec ce motif : jamais
// de repli silencieux sans la CA.
func clientHTTP(delai time.Duration) *http.Client {
	tr, err := transportAvecCA(os.Getenv(VariableCA))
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
	racines, err := x509.SystemCertPool()
	if err != nil || racines == nil {
		racines = x509.NewCertPool()
	}
	if !racines.AppendCertsFromPEM(pem) {
		return nil, fmt.Errorf("%s : aucun certificat dans %s", VariableCA, chemin)
	}
	tr := http.DefaultTransport.(*http.Transport).Clone()
	tr.TLSClientConfig = &tls.Config{RootCAs: racines, MinVersion: tls.VersionTLS12}
	return tr, nil
}

type transportEnErreur struct{ err error }

func (t transportEnErreur) RoundTrip(*http.Request) (*http.Response, error) { return nil, t.err }
