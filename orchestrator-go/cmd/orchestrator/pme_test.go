package main

import (
	"context"
	"io"
	"log/slog"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/amane/orchestrator-go/bootstrap"
	"github.com/amane/orchestrator-go/consensus"
	"github.com/amane/orchestrator-go/portail"
	clientv3 "go.etcd.io/etcd/client/v3"
)

var logDiscret = slog.New(slog.NewTextHandler(io.Discard, nil))

func TestJetonClusterStableEtOpaque(t *testing.T) {
	a := jetonCluster("6f1c2d3e-0000-4000-8000-000000000001")
	if a != jetonCluster("6f1c2d3e-0000-4000-8000-000000000001") {
		t.Fatal("le jeton de cluster doit être identique sur toutes les machines")
	}
	if a == jetonCluster("autre-tenant") || strings.Contains(a, "6f1c2d3e") {
		t.Fatalf("jeton de cluster non opaque ou non distinctif : %q", a)
	}
}

func TestParsePatroniNodes(t *testing.T) {
	nodes, err := parsePatroniNodes("pg-a@http://10.0.0.1:8008, pg-b@http://10.0.0.2:8008")
	if err != nil || len(nodes) != 2 || nodes[1].PatroniURL != "http://10.0.0.2:8008" {
		t.Fatalf("analyse : %+v, %v", nodes, err)
	}
	for _, mauvais := range []string{"", "sans-arobase", "@http://h:8008"} {
		if _, err := parsePatroniNodes(mauvais); err == nil {
			t.Errorf("%q aurait dû être refusé", mauvais)
		}
	}
}

func argsInit(t *testing.T, extra ...string) ([]string, string) {
	d := t.TempDir()
	config := filepath.Join(d, "etcd", "etcd.env")
	args := []string{
		"-nom", "poste-a", "-ip", "192.168.1.10", "-jeton", "jeton-1",
		"-donnees-etcd", filepath.Join(d, "etcd-data"), "-config-etcd", config,
		"-dossier-secrets", filepath.Join(d, "secrets"), "-dossier-haproxy", filepath.Join(d, "haproxy"),
		"-uid-orchestrateur", strconv.Itoa(os.Getuid()),
	}
	return append(args, extra...), config
}

func TestCmdInitPremiereMachine(t *testing.T) {
	args, config := argsInit(t)
	if code := cmdInit(args); code != 0 {
		t.Fatalf("code de sortie %d", code)
	}
	b, err := os.ReadFile(config)
	if err != nil || !strings.Contains(string(b), "ETCD_INITIAL_CLUSTER_STATE='new'") {
		t.Fatalf("configuration inattendue : %s, %v", b, err)
	}
}

func TestJetonEnregistrementDrapeauPuisVariable(t *testing.T) {
	t.Setenv("AMANE_JETON", " jeton-variable \n")
	if j := jetonEnregistrement("jeton-drapeau"); j != "jeton-drapeau" {
		t.Fatalf("le drapeau -jeton doit rester prioritaire, obtenu %q", j)
	}
	if j := jetonEnregistrement(""); j != "jeton-variable" {
		t.Fatalf("sans -jeton, AMANE_JETON doit être lu (espaces retirés), obtenu %q", j)
	}
	t.Setenv("AMANE_JETON", "")
	if j := jetonEnregistrement(""); j != "" {
		t.Fatalf("ni drapeau ni variable : jeton vide attendu, obtenu %q", j)
	}
}

func TestCmdInitJetonParVariable(t *testing.T) {
	// F3 : le jeton passé en argument est visible de tout utilisateur de
	// l'hôte (`ps`). Passé par AMANE_JETON, il doit servir de la même façon.
	var recu atomic.Value
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		recu.Store(strings.TrimPrefix(r.Header.Get("Authorization"), "Bearer "))
		w.Write([]byte(`{"action": "fonder", "pairs": [], "premier_serveur": true}`))
	}))
	defer srv.Close()
	t.Setenv("AMANE_JETON", "jeton-variable")
	args, config := argsInit(t, "-portail", srv.URL)
	args = append(args[:4], args[6:]...) // retire « -jeton jeton-1 »
	if strings.Contains(strings.Join(args, " "), "-jeton") {
		t.Fatalf("le test doit lancer init sans -jeton : %v", args)
	}
	if code := cmdInit(args); code != 0 {
		t.Fatalf("code de sortie %d", code)
	}
	if v, _ := recu.Load().(string); v != "jeton-variable" {
		t.Fatalf("jeton transmis au portail : %q, attendu jeton-variable", v)
	}
	b, err := os.ReadFile(config)
	if err != nil || !strings.Contains(string(b), jetonCluster("jeton-variable")) {
		t.Fatalf("le jeton de cluster etcd doit dériver d'AMANE_JETON : %s, %v", b, err)
	}
}

func TestCmdInitPrepareLesSecretsDePgAdmin(t *testing.T) {
	// F1b : volume distinct, seul monté dans pgAdmin.
	dossier := filepath.Join(t.TempDir(), "secrets-pgadmin")
	args, _ := argsInit(t, "-dossier-secrets-pgadmin", dossier)
	if code := cmdInit(args); code != 0 {
		t.Fatalf("code de sortie %d", code)
	}
	if info, err := os.Stat(dossier); err != nil || !info.IsDir() {
		t.Fatalf("dossier des secrets de pgAdmin non préparé : %v", err)
	}
}

func TestCmdInitPrepareLesSecretsDeLApplication(t *testing.T) {
	// Dossier distinct du volume `secrets` du cluster : seul monté dans le
	// conteneur de l'application hébergée.
	dossier := filepath.Join(t.TempDir(), "secrets-application")
	args, _ := argsInit(t, "-dossier-secrets-application", dossier)
	if code := cmdInit(args); code != 0 {
		t.Fatalf("code de sortie %d", code)
	}
	if info, err := os.Stat(dossier); err != nil || !info.IsDir() {
		t.Fatalf("dossier des secrets de l'application non préparé : %v", err)
	}
}

func TestCmdInitPairsDuPortailInjoignables(t *testing.T) {
	// Le portail annonce une autre machine, qui ne répond pas : refus.
	// 192.0.2.1 (RFC 5737, jamais routée) et surtout pas 127.0.0.1 : sur un
	// poste de développement, 127.0.0.1:2379 est l'etcd de la stack compose,
	// que l'amorçage rejoindrait (member add) en lui faisant perdre son quorum.
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Write([]byte(`{"action": "rejoindre", "pairs": ["192.0.2.1"], "premier_serveur": false}`))
	}))
	defer srv.Close()
	args, config := argsInit(t, "-portail", srv.URL, "-delai", "1ms")
	if code := cmdInit(args); code == 0 {
		t.Fatal("l'amorçage doit échouer plutôt que créer un cluster séparé")
	}
	if _, err := os.Stat(config); err == nil {
		t.Fatal("aucune configuration etcd ne doit être écrite")
	}
}

// valeurArg renvoie la valeur d'un drapeau de argsInit.
func valeurArg(args []string, drapeau string) string {
	for i, a := range args {
		if a == drapeau {
			return args[i+1]
		}
	}
	return ""
}

func TestCmdInitPremierServeurDesigneParLePortail(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Write([]byte(`{"action": "fonder", "pairs": [], "premier_serveur": true}`))
	}))
	defer srv.Close()
	args, config := argsInit(t, "-portail", srv.URL)
	if code := cmdInit(args); code != 0 {
		t.Fatalf("code de sortie %d", code)
	}
	if b, err := os.ReadFile(config); err != nil || !strings.Contains(string(b), "ETCD_INITIAL_CLUSTER_STATE='new'") {
		t.Fatalf("cluster à créer : %s, %v", b, err)
	}
	role, err := os.ReadFile(filepath.Join(valeurArg(args, "-dossier-secrets"), bootstrap.FichierRole))
	if err != nil || !strings.Contains(string(role), "export NODE_MODE='active'") {
		t.Fatalf("le premier serveur génère la DEK : %s, %v", role, err)
	}
}

func TestCmdInitRefusDeLicenceArreteTout(t *testing.T) {
	// Une machine hors licence n'entre pas dans etcd, et n'attend pas 10 min.
	var appels atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		appels.Add(1)
		w.WriteHeader(http.StatusForbidden)
		w.Write([]byte(`{"status": "refused", "reason": "licence_exceeded", "message": "Nombre maximum de postes atteint (2/2)."}`))
	}))
	defer srv.Close()
	args, config := argsInit(t, "-portail", srv.URL)
	if code := cmdInit(args); code == 0 {
		t.Fatal("une machine refusée ne doit pas s'amorcer")
	}
	if appels.Load() != 1 {
		t.Fatalf("un refus n'est pas réessayé : %d appels", appels.Load())
	}
	if _, err := os.Stat(config); err == nil {
		t.Fatal("aucune configuration etcd ne doit être écrite")
	}
}

func TestCmdInitMachineInstalleeSansPortail(t *testing.T) {
	// Relance de la pile, portail injoignable : la machine appartient déjà au
	// cluster, elle doit démarrer sans l'interroger.
	var appels atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		appels.Add(1)
		w.WriteHeader(http.StatusServiceUnavailable)
	}))
	defer srv.Close()
	args, config := argsInit(t, "-portail", srv.URL, "-delai", "1ms")
	if err := os.MkdirAll(filepath.Join(valeurArg(args, "-donnees-etcd"), "member"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(filepath.Dir(config), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(config, []byte("export ETCD_NAME='poste-a'\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if code := cmdInit(args); code != 0 {
		t.Fatalf("code de sortie %d", code)
	}
	if appels.Load() != 0 {
		t.Fatalf("portail interrogé %d fois par une machine déjà installée", appels.Load())
	}
}

func TestCmdInitTemoinAttendUnServeur(t *testing.T) {
	var genre atomic.Value
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		b, _ := io.ReadAll(r.Body)
		genre.Store(string(b))
		w.Write([]byte(`{"action": "attendre", "pairs": [], "premier_serveur": false}`))
	}))
	defer srv.Close()
	args, config := argsInit(t, "-portail", srv.URL, "-delai", "1ms", "-dossier-temoin", filepath.Join(t.TempDir(), "temoin"))
	if code := cmdInit(args); code == 0 {
		t.Fatal("un témoin seul ne doit pas fonder de cluster")
	}
	if g, _ := genre.Load().(string); !strings.Contains(g, `"node_kind":"temoin"`) {
		t.Fatalf("type de machine transmis : %s", g)
	}
	if _, err := os.Stat(config); err == nil {
		t.Fatal("aucune configuration etcd ne doit être écrite")
	}
}

func TestCmdInitAncienPortailGardeLAncienComportement(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/api/devices/amorcage/" {
			w.WriteHeader(http.StatusForbidden)
			w.Write([]byte(`{"detail":"Authentication credentials were not provided."}`))
			return
		}
		w.Write([]byte(`{"active_nodes": []}`))
	}))
	defer srv.Close()
	args, config := argsInit(t, "-portail", srv.URL)
	if code := cmdInit(args); code != 0 {
		t.Fatalf("code de sortie %d", code)
	}
	if b, err := os.ReadFile(config); err != nil || !strings.Contains(string(b), "ETCD_INITIAL_CLUSTER_STATE='new'") {
		t.Fatalf("configuration inattendue : %s, %v", b, err)
	}
	// Sans désignation, le NODE_MODE de l'installeur reste en vigueur.
	if _, err := os.Stat(filepath.Join(valeurArg(args, "-dossier-secrets"), bootstrap.FichierRole)); err == nil {
		t.Fatal("aucun rôle ne doit être écrit sans désignation du portail")
	}
}

func TestLancerTemoinSignaleLeTemoinJusquALArret(t *testing.T) {
	var annonces atomic.Int32
	var corps atomic.Value
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		b, _ := io.ReadAll(r.Body)
		corps.Store(string(b))
		annonces.Add(1)
		w.WriteHeader(http.StatusCreated)
	}))
	defer srv.Close()
	t.Setenv("AMANE_JETON", "jeton-temoin")
	fichierID := filepath.Join(t.TempDir(), "temoin", "installation-id")
	ctx, cancel := context.WithTimeout(context.Background(), 400*time.Millisecond)
	defer cancel()
	code := lancerTemoin(ctx, []string{"-portail", srv.URL, "-ip", "192.168.1.30", "-nom", "temoin-a",
		"-identifiant", fichierID, "-periode", "50ms"})
	if code != 0 {
		t.Fatalf("code de sortie %d", code)
	}
	if annonces.Load() < 2 {
		t.Fatalf("annonces périodiques attendues, reçues : %d", annonces.Load())
	}
	c, _ := corps.Load().(string)
	for _, attendu := range []string{`"node_kind":"temoin"`, `"tenant_token":"jeton-temoin"`, `"node_addr":"192.168.1.30:2379"`} {
		if !strings.Contains(c, attendu) {
			t.Errorf("annonce sans %s : %s", attendu, c)
		}
	}
	if _, err := os.Stat(fichierID); err != nil {
		t.Fatalf("identifiant d'installation non créé : %v", err)
	}
}

func clientEtcdDeTest(t *testing.T) *clientv3.Client {
	t.Helper()
	endpoints := os.Getenv("AMANE_TEST_ETCD")
	if endpoints == "" {
		t.Skip("AMANE_TEST_ETCD non défini — intégration etcd réelle ignorée")
	}
	cli, err := consensus.NewClient([]string{endpoints})
	if err != nil {
		t.Fatalf("client etcd: %v", err)
	}
	t.Cleanup(func() { cli.Close() })
	return cli
}

func TestProvisionnerSansPrimaireAttendSansEchouer(t *testing.T) {
	// Aucun membre Patroni sous ce scope : la provision attend un primaire et
	// rend la main proprement à l'annulation, sans paniquer ni boucler.
	cli := clientEtcdDeTest(t)
	ctx, cancel := context.WithTimeout(context.Background(), 1500*time.Millisecond)
	defer cancel()
	debut := time.Now()
	provisionner(ctx, cli, "scope-sans-primaire-"+strconv.FormatInt(time.Now().UnixNano(), 36),
		bootstrap.Secrets{Superutilisateur: "su", Replication: "re", Amane: "am", PgAdmin: "pa"}, logDiscret)
	if d := time.Since(debut); d > 6*time.Second {
		t.Fatalf("provisionner n'a pas rendu la main à l'annulation (%v)", d)
	}
}

func TestProduireSecretsApplicationNEcritRienSansPrimaire(t *testing.T) {
	cli := clientEtcdDeTest(t)
	cli.Delete(context.Background(), bootstrap.CleSecretApplication)
	t.Cleanup(func() { cli.Delete(context.Background(), bootstrap.CleSecretApplication) })
	chemin := filepath.Join(t.TempDir(), "application.env")
	ctx, cancel := context.WithTimeout(context.Background(), 1500*time.Millisecond)
	defer cancel()
	produireSecretsApplication(ctx, cli, chemin, "scope-sans-primaire-"+strconv.FormatInt(time.Now().UnixNano(), 36),
		bootstrap.Secrets{Superutilisateur: "su", Replication: "re", Amane: "am", PgAdmin: "pa"}, logDiscret)
	if _, err := os.Stat(chemin); err == nil {
		t.Fatal("identifiants de l'application écrits alors qu'aucun primaire n'a créé sa base")
	}
	// Le mot de passe de l'application est créé une fois dans etcd.
	r, err := cli.Get(context.Background(), bootstrap.CleSecretApplication)
	if err != nil || len(r.Kvs) != 1 {
		t.Fatalf("secret de l'application absent d'etcd : %v", err)
	}
}

func TestSignalerTemoin(t *testing.T) {
	var appels atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		appels.Add(1)
		w.WriteHeader(http.StatusOK)
	}))
	defer srv.Close()
	ctx, cancel := context.WithTimeout(context.Background(), 120*time.Millisecond)
	defer cancel()
	signalerTemoin(ctx, portail.Nouveau(srv.URL, "jeton-1"), portail.Annonce{Type: "temoin"}, 20*time.Millisecond, logDiscret)
	if appels.Load() < 2 {
		t.Fatalf("signalements répétés attendus, reçu %d", appels.Load())
	}
}

// TestProduireSecretsAgainstEtcd : le fichier de secrets est écrit à partir
// des secrets du cluster. Usage : AMANE_TEST_ETCD=localhost:2379 go test ./cmd/orchestrator/ -v
func TestProduireSecretsAgainstEtcd(t *testing.T) {
	endpoints := os.Getenv("AMANE_TEST_ETCD")
	if endpoints == "" {
		t.Skip("AMANE_TEST_ETCD non défini — intégration etcd réelle ignorée")
	}
	cli, err := consensus.NewClient([]string{endpoints})
	if err != nil {
		t.Fatalf("client etcd: %v", err)
	}
	defer cli.Close()
	cli.Delete(context.Background(), bootstrap.CleSecrets)
	defer cli.Delete(context.Background(), bootstrap.CleSecrets)

	chemin := filepath.Join(t.TempDir(), "postgresql.env")
	produireSecrets(context.Background(), cli, chemin, logDiscret)
	b, err := os.ReadFile(chemin)
	if err != nil || !strings.Contains(string(b), "export PGPASSWORD_SUPERUSER=") {
		t.Fatalf("fichier de secrets inattendu : %s, %v", b, err)
	}
}
