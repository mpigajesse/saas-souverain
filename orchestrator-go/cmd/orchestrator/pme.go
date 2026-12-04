package main

// Sous-commandes de la pile PME (refonte V3, ADR-005).

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"flag"
	"log/slog"
	"net"
	"os"
	"os/signal"
	"strings"
	"syscall"
	"time"

	clientv3 "go.etcd.io/etcd/client/v3"

	"github.com/amane/orchestrator-go/bootstrap"
	"github.com/amane/orchestrator-go/dcs"
	"github.com/amane/orchestrator-go/portail"
	"github.com/amane/orchestrator-go/provision"
)

func loggerJSON() *slog.Logger {
	l := slog.New(slog.NewJSONHandler(os.Stdout, &slog.HandlerOptions{Level: slog.LevelInfo}))
	slog.SetDefault(l)
	return l
}

// cmdInit amorce la machine avant le démarrage d'etcd : dossiers des volumes,
// puis appartenance au cluster etcd (création ou ajout). Exécuté une fois par
// démarrage de la pile, par un conteneur d'initialisation.
func cmdInit(args []string) int {
	fs := flag.NewFlagSet("init", flag.ExitOnError)
	nom := fs.String("nom", "", "nom de la machine (membre etcd et Patroni)")
	ip := fs.String("ip", "", "IP LAN de la machine, annoncée aux autres")
	urlPortail := fs.String("portail", "", "URL du portail éditeur (liste des machines déjà installées)")
	jeton := fs.String("jeton", "", "jeton d'enregistrement du tenant (sinon variable AMANE_JETON)")
	pairs := fs.String("pairs", "", "IP des autres machines, séparées par des virgules (remplace la liste du portail)")
	nouveau := fs.Bool("nouveau-cluster", false, "créer un nouveau cluster etcd même si des machines sont connues (action explicite)")
	donnees := fs.String("donnees-etcd", "/etcd-data", "dossier de données etcd (volume partagé avec etcd)")
	config := fs.String("config-etcd", "/amane/etcd/etcd.env", "fichier de configuration etcd produit")
	secrets := fs.String("dossier-secrets", "", "dossier des secrets à préparer (serveur uniquement)")
	// Dossier distinct, seul monté dans le conteneur de l'application hébergée :
	// elle n'y lit que ses propres identifiants, jamais ceux du cluster
	// (superutilisateur PostgreSQL, réplication, pgAdmin, rôle amane).
	secretsApplication := fs.String("dossier-secrets-application", "", "dossier des identifiants de l'application hébergée à préparer (serveur avec application)")
	// Dossier distinct, seul monté dans pgAdmin : il n'y lit que son propre
	// mot de passe (F1b).
	secretsPgAdmin := fs.String("dossier-secrets-pgadmin", "", "dossier du mot de passe de pgAdmin à préparer (serveur)")
	copier := fs.String("copier-binaire", "", "dossier où déposer le binaire statique de l'orchestrateur (lanceur de l'application, étape 3)")
	temoin := fs.String("dossier-temoin", "", "dossier de l'identifiant du témoin à préparer (témoin uniquement)")
	dossierHAProxy := fs.String("dossier-haproxy", "", "dossier HAProxy à préparer (serveur uniquement)")
	uid := fs.Int("uid-orchestrateur", 10001, "uid de l'orchestrateur, propriétaire des dossiers qu'il écrit")
	dossierMaillage := fs.String("maillage", "", "dossier public du maillage WireGuard (F2b) : etcd passe par le tunnel, les machines connues en viennent")
	var proprietaires []bootstrap.Proprietaire
	fs.Func("proprietaire", "volume à remettre au compte de son conteneur, /dossier=uid:gid (répétable, F4b)", func(s string) error {
		p, err := bootstrap.LireProprietaire(s)
		proprietaires = append(proprietaires, p)
		return err
	})
	delai := fs.Duration("delai", 10*time.Minute, "attente maximale d'une machine joignable")
	fs.Parse(args)
	*jeton = jetonEnregistrement(*jeton)
	logger := loggerJSON()

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	if err := bootstrap.PreparerDossiers([]string{*secrets, *secretsApplication, *secretsPgAdmin, *temoin}, *dossierHAProxy, *uid); err != nil {
		logger.Error("préparation des dossiers impossible", "err", err)
		return 1
	}
	if *copier != "" {
		if err := copierBinaire(*copier); err != nil {
			logger.Error("copie du lanceur impossible", "dossier", *copier, "err", err)
			return 1
		}
	}

	o := bootstrap.Options{
		Nom:            *nom,
		IP:             *ip,
		Jeton:          jetonCluster(*jeton),
		DossierDonnees: *donnees,
		FichierConfig:  *config,
		NouveauCluster: *nouveau,
		Delai:          *delai,
		Pause:          5 * time.Second,
	}
	var listePairs []string
	var decision *portail.Decision
	switch {
	case *dossierMaillage != "":
		if err := optionsEtcdMaillage(&o, *dossierMaillage); err != nil {
			logger.Error("maillage indisponible", "dossier", *dossierMaillage, "err", err)
			return 1
		}
		listePairs = o.Pairs
	case bootstrap.DejaInitialise(*donnees):
		// Redémarrage : la machine appartient déjà au cluster. Le portail
		// n'est pas consulté, son indisponibilité ne doit pas arrêter une PME.
	case *pairs != "":
		listePairs = strings.Split(*pairs, ",")
	case *urlPortail != "":
		genre := "serveur"
		if *temoin != "" {
			genre = "temoin"
		}
		d, err := demanderAmorcage(ctx, portail.Nouveau(*urlPortail, *jeton), *ip, *nom, genre, *nouveau, *delai, logger)
		if err != nil {
			logger.Error("amorçage non autorisé par le portail", "err", err)
			return 1
		}
		listePairs = d.Pairs
		if d.Action != "" {
			decision = &d
		}
	}
	logger.Info("machines déjà installées", "pairs", listePairs)

	o.Pairs = listePairs
	plan, err := bootstrap.PreparerEtcd(ctx, o, bootstrap.APIClient{Delai: 5 * time.Second}, logger)
	if err != nil {
		logger.Error("amorçage etcd impossible", "err", err)
		return 1
	}
	// Création forcée (-nouveau-cluster) : l'opérateur décide, NODE_MODE compris.
	if decision != nil && *secrets != "" && !*nouveau {
		if err := bootstrap.EcrireRole(*secrets, decision.PremierServeur); err != nil {
			logger.Error("écriture du rôle du nœud impossible", "err", err)
			return 1
		}
	}
	// En dernier : l'amorçage vient d'écrire dans le volume d'etcd.
	for _, p := range proprietaires {
		n, err := bootstrap.Approprier(p)
		if err != nil {
			logger.Error("droits du volume impossibles", "dossier", p.Dossier, "err", err)
			return 1
		}
		if n > 0 {
			logger.Info("volume remis à son compte", "dossier", p.Dossier, "uid", p.UID, "fichiers", n)
		}
	}
	logger.Info("amorçage etcd terminé", "etat", plan.Etat, "cluster", plan.Cluster, "deja_initialise", plan.DejaInitialise)
	return 0
}

// pauseAmorcage : intervalle entre deux demandes au portail.
const pauseAmorcage = 5 * time.Second

// demanderAmorcage obtient du portail la décision pour cette machine. Sans
// réponse, impossible de savoir s'il faut créer ou rejoindre un cluster : on
// attend plutôt que de deviner. Un refus (licence, jeton) est définitif.
//
// Avec un portail antérieur à ADR-012, la décision a une Action vide et
// seulement la liste des machines annoncées (ancien comportement), pour que
// l'image de l'orchestrateur puisse être publiée avant la mise à jour du
// portail.
func demanderAmorcage(ctx context.Context, client *portail.Client, ip, nom, genre string, nouveau bool, delai time.Duration, logger *slog.Logger) (portail.Decision, error) {
	limite := time.Now().Add(delai)
	for {
		d, err := client.Amorcer(ctx, ip, nom, genre)
		if errors.Is(err, portail.ErrSansAmorcage) {
			logger.Warn("installations simultanées non protégées : mettre le portail à jour", "err", err)
			d = portail.Decision{}
			d.Pairs, err = client.Pairs(ctx, ip)
		}
		if err == nil && d.Action == portail.ActionAttendre && !nouveau {
			err = errors.New("aucun serveur du cluster n'est encore connu du portail : installer d'abord un serveur")
		}
		if err == nil {
			return d, nil
		}
		if errors.Is(err, portail.ErrRefus) || ctx.Err() != nil || time.Now().After(limite) {
			return portail.Decision{}, err
		}
		logger.Warn("amorçage en attente du portail, nouvelle tentative", "err", err)
		select {
		case <-ctx.Done():
			return portail.Decision{}, ctx.Err()
		case <-time.After(pauseAmorcage):
		}
	}
}

// jetonEnregistrement renvoie le jeton d'enregistrement du tenant : le
// drapeau -jeton s'il est donné, sinon la variable AMANE_JETON. Un argument
// de ligne de commande est lisible par tout utilisateur de l'hôte (`ps`
// montre les processus des conteneurs) ; l'environnement d'un processus ne
// l'est que par son propriétaire et root (F3). Le drapeau reste accepté pour
// les piles déjà installées.
func jetonEnregistrement(drapeau string) string {
	if drapeau != "" {
		return drapeau
	}
	return strings.TrimSpace(os.Getenv("AMANE_JETON"))
}

// jetonCluster dérive l'initial-cluster-token etcd du jeton du tenant : deux
// PME sur un même réseau ne peuvent pas fusionner leurs clusters, et le jeton
// lui-même n'est pas recopié dans la configuration d'etcd.
func jetonCluster(jeton string) string {
	h := sha256.Sum256([]byte("amane-etcd:" + jeton))
	return "amane-" + hex.EncodeToString(h[:8])
}

// cmdTemoin signale régulièrement le témoin etcd au portail (il n'a pas de
// nœud AMANE pour le faire à sa place). Seules des métadonnées sont envoyées.
func cmdTemoin(args []string) int {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	return lancerTemoin(ctx, args)
}

// lancerTemoin signale le témoin jusqu'à l'annulation de ctx.
func lancerTemoin(ctx context.Context, args []string) int {
	fs := flag.NewFlagSet("temoin", flag.ExitOnError)
	urlPortail := fs.String("portail", "", "URL du portail éditeur")
	jeton := fs.String("jeton", "", "jeton d'enregistrement du tenant (sinon variable AMANE_JETON)")
	ip := fs.String("ip", "", "IP LAN du témoin")
	nom := fs.String("nom", "", "nom de la machine affiché dans la console")
	fichierID := fs.String("identifiant", "/amane/temoin/installation-id", "fichier de l'UUID d'installation")
	port := fs.String("port", "2379", "port annoncé au portail (celui du tunnel avec le maillage)")
	periode := fs.Duration("periode", 30*time.Second, "intervalle entre deux signalements")
	fs.Parse(args)
	*jeton = jetonEnregistrement(*jeton)
	logger := loggerJSON()

	id, err := portail.IdentifiantInstallation(*fichierID)
	if err != nil {
		logger.Error("identifiant d'installation indisponible", "err", err)
		return 1
	}
	client := portail.Nouveau(*urlPortail, *jeton)
	annonce := portail.Annonce{
		InstallationID: id,
		Adresse:        net.JoinHostPort(*ip, *port),
		Hostname:       *nom,
		Type:           "temoin",
	}
	logger.Info("témoin etcd démarré", "installation_id", id, "adresse", annonce.Adresse)
	signalerTemoin(ctx, client, annonce, *periode, logger)
	return 0
}

// signalerTemoin annonce le témoin au portail à intervalle régulier, jusqu'à
// l'annulation de ctx. Un portail injoignable n'arrête pas le témoin : etcd
// n'en dépend pas.
func signalerTemoin(ctx context.Context, client *portail.Client, annonce portail.Annonce, periode time.Duration, logger *slog.Logger) {
	for {
		if err := client.Annoncer(ctx, annonce); err != nil {
			logger.Warn("signalement au portail impossible", "err", err)
		}
		select {
		case <-ctx.Done():
			return
		case <-time.After(periode):
		}
	}
}

// produireSecrets obtient les secrets du cluster (créés par la première
// machine) et les écrit pour les conteneurs locaux. Réessaie tant qu'etcd
// n'est pas prêt : Spilo, le nœud et pgAdmin attendent ce fichier.
func produireSecrets(ctx context.Context, cli *clientv3.Client, chemin string, logger *slog.Logger) (bootstrap.Secrets, bool) {
	for {
		lecture, cancel := context.WithTimeout(ctx, 5*time.Second)
		s, cree, err := bootstrap.ObtenirSecrets(lecture, cli)
		cancel()
		if err == nil {
			if err := bootstrap.EcrireEnvSecrets(chemin, s); err != nil {
				logger.Error("écriture des secrets impossible", "fichier", chemin, "err", err)
				return bootstrap.Secrets{}, false
			}
			logger.Info("secrets PostgreSQL disponibles", "crees_par_cette_machine", cree)
			return s, true
		}
		logger.Warn("secrets du cluster indisponibles, nouvelle tentative", "err", err)
		select {
		case <-ctx.Done():
			return bootstrap.Secrets{}, false
		case <-time.After(2 * time.Second):
		}
	}
}

// produireSecretsApplication obtient le mot de passe de la base de
// l'application hébergée, crée son rôle et sa base sur le primaire, puis écrit
// le fichier lu par le lanceur. L'application rejoint sa base par HAProxy.
func produireSecretsApplication(ctx context.Context, cli *clientv3.Client, chemin, scope string, s bootstrap.Secrets, logger *slog.Logger) {
	for {
		lecture, cancel := context.WithTimeout(ctx, 10*time.Second)
		mdp, err := bootstrap.ObtenirSecretApplication(lecture, cli)
		if err == nil {
			var primaire dcs.Membre
			if primaire, err = dcs.Primaire(lecture, cli, scope); err == nil {
				err = provision.GarantirRole(lecture, provision.DSNSuperutilisateur(primaire.HotePG, s.Superutilisateur),
					provision.RoleApplication, provision.BaseApplication, mdp)
			}
			if err == nil {
				err = bootstrap.EcrireEnvApplication(chemin, provision.RoleApplication, mdp, "amane-haproxy", "5000", provision.BaseApplication)
			}
		}
		cancel()
		if err == nil {
			logger.Info("base de l'application prête", "role", provision.RoleApplication, "base", provision.BaseApplication)
			return
		}
		logger.Warn("base de l'application en attente", "err", err)
		select {
		case <-ctx.Done():
			return
		case <-time.After(3 * time.Second):
		}
	}
}

// provisionner crée sur le primaire le rôle et la base du nœud (idempotent),
// en réessayant tant qu'aucun primaire n'est disponible.
func provisionner(ctx context.Context, cli *clientv3.Client, scope string, s bootstrap.Secrets, logger *slog.Logger) {
	for {
		lecture, cancel := context.WithTimeout(ctx, 10*time.Second)
		primaire, err := dcs.Primaire(lecture, cli, scope)
		if err == nil {
			err = provision.Garantir(lecture, provision.DSNSuperutilisateur(primaire.HotePG, s.Superutilisateur), s.Amane)
		}
		cancel()
		if err == nil {
			logger.Info("rôle et base du nœud prêts sur le primaire", "role", provision.Role, "base", provision.Base)
			return
		}
		logger.Warn("provision PostgreSQL en attente", "err", err)
		select {
		case <-ctx.Done():
			return
		case <-time.After(3 * time.Second):
		}
	}
}
