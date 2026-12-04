package main

// Sous-commande `maillage` de la pile PME (F2b) : le tunnel WireGuard qui relie
// les machines d'un cluster. Conteneur amane-maillage, un port UDP publié.

import (
	"context"
	"flag"
	"fmt"
	"io"
	"log/slog"
	"net"
	"net/netip"
	"os"
	"os/signal"
	"syscall"
	"time"

	"github.com/amane/orchestrator-go/bootstrap"
	"github.com/amane/orchestrator-go/maillage"
	"github.com/amane/orchestrator-go/portail"
)

// codeErreurDefinitive : l'administrateur doit agir (code de cluster).
const codeErreurDefinitive = 3

type optionsMaillage struct {
	nom, ip, portail, jeton        string
	port                           int
	prive, public, hote, ecoute    string
	etcd, postgresql               string
	nouveau                        bool
	periode                        time.Duration
	afficher, enregistrer, enrolee bool
}

func cmdMaillage(args []string) int {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	return lancerMaillage(ctx, args, os.Stdin, os.Stdout)
}

func lancerMaillage(ctx context.Context, args []string, entree io.Reader, sortie io.Writer) int {
	var o optionsMaillage
	fs := flag.NewFlagSet("maillage", flag.ContinueOnError)
	fs.StringVar(&o.nom, "nom", "", "nom de la machine (membre etcd et Patroni)")
	fs.StringVar(&o.ip, "ip", "", "IP LAN de la machine, annoncée aux autres")
	fs.IntVar(&o.port, "port", maillage.PortUDP, "port UDP du tunnel, publié sur l'IP LAN")
	fs.StringVar(&o.portail, "portail", "", "URL du portail éditeur (boîte aux lettres des annonces)")
	fs.StringVar(&o.jeton, "jeton", "", "jeton d'enregistrement du tenant (sinon variable AMANE_JETON)")
	fs.StringVar(&o.prive, "dossier-prive", "/amane/maillage-prive", "clé privée, code de cluster et état (monté dans ce seul conteneur)")
	fs.StringVar(&o.public, "dossier-public", "/amane/maillage", "numéro et adresses lus par les autres conteneurs")
	fs.StringVar(&o.hote, "hote", "amane-maillage", "nom sous lequel les autres conteneurs joignent celui-ci")
	fs.StringVar(&o.ecoute, "ecoute", "", "adresse d'écoute des ports locaux (toutes par défaut)")
	fs.StringVar(&o.etcd, "etcd", "amane-etcd", "hôte du conteneur etcd local")
	fs.StringVar(&o.postgresql, "postgresql", "", "hôte du conteneur PostgreSQL et Patroni local (vide : témoin)")
	fs.BoolVar(&o.nouveau, "nouveau-cluster", false, "créer un nouveau code même si d'anciennes machines sont annoncées (action explicite)")
	fs.DurationVar(&o.periode, "periode", 15*time.Second, "intervalle entre deux échanges avec le portail")
	fs.BoolVar(&o.afficher, "afficher-code", false, "afficher le code de cluster et quitter")
	fs.BoolVar(&o.enregistrer, "enregistrer-code", false, "enregistrer le code de cluster lu sur l'entrée standard et quitter")
	fs.BoolVar(&o.enrolee, "enrolee", false, "quitter avec 0 si cette machine appartient déjà au maillage, 1 sinon")
	if err := fs.Parse(args); err != nil {
		return 2
	}

	local, err := maillage.Charger(o.prive)
	if err != nil {
		fmt.Fprintln(os.Stderr, "ERREUR :", err)
		return 1
	}
	code, aUnCode := local.Code()
	switch {
	case o.enrolee:
		if local.Enrolee() {
			return 0
		}
		return 1
	case o.afficher:
		if !aUnCode || !local.Enrolee() {
			fmt.Fprintln(os.Stderr, "ERREUR : le code de cluster n'est pas encore disponible sur cette machine")
			return 1
		}
		fmt.Fprintln(sortie, code.Afficher())
		return 0
	case o.enregistrer:
		saisie, err := io.ReadAll(io.LimitReader(entree, 256))
		if err == nil {
			code, err = maillage.LireCode(string(saisie))
		}
		if err == nil {
			err = local.PoserCode(code)
		}
		if err != nil {
			fmt.Fprintln(os.Stderr, "ERREUR :", err)
			return codeErreurDefinitive
		}
		return 0
	}

	o.jeton = jetonEnregistrement(o.jeton)
	return servirMaillage(ctx, o, local, portail.BoiteMaillage{Client: portail.Nouveau(o.portail, o.jeton)}, loggerJSON())
}

func servirMaillage(ctx context.Context, o optionsMaillage, local *maillage.Local, boite maillage.Boite, logger *slog.Logger) int {
	ip, err := netip.ParseAddr(o.ip)
	if err != nil || o.port < 1 || o.port > 65535 {
		logger.Error("adresse de la machine invalide", "ip", o.ip, "port", o.port)
		return 2
	}
	adresse := netip.AddrPortFrom(ip, uint16(o.port)) // #nosec G115 -- borné ci-dessus

	for {
		err := local.Enroler(ctx, boite, o.nom, adresse, o.nouveau)
		if err == nil {
			break
		}
		if maillage.Definitive(err) {
			logger.Error("maillage : enrôlement refusé", "err", err)
			return codeErreurDefinitive
		}
		// Sans réponse du portail, impossible de savoir s'il faut créer ou
		// rejoindre un cluster : on attend plutôt que de deviner.
		logger.Warn("maillage : enrôlement en attente du portail", "err", err)
		if !pause(ctx, 5*time.Second) {
			return 0
		}
	}
	logger.Info("maillage : machine enrôlée", "nom", local.Soi.Nom, "numero", local.Soi.Numero, "adresse", local.Soi.Adresse)

	services := []maillage.Service{
		{Base: maillage.BaseEtcdClient, Cible: cible(o.etcd, "2379")},
		{Base: maillage.BaseEtcdPair, Cible: cible(o.etcd, "2380")},
		{Base: maillage.BasePostgreSQL, Cible: cible(o.postgresql, "5432")},
		{Base: maillage.BasePatroni, Cible: cible(o.postgresql, "8008")},
	}
	code, _ := local.Code()
	tunnel, err := maillage.Ouvrir(code, local.Cle, local.Soi, services, o.ecoute, logger)
	if err != nil {
		logger.Error("maillage : tunnel impossible", "err", err)
		return 1
	}
	defer tunnel.Fermer()

	appliquer := func() bool {
		if err := tunnel.Relier(local.Registre.Pairs()); err != nil {
			logger.Error("maillage : machine non reliée", "err", err)
		}
		if err := local.Publier(o.public, o.hote); err != nil {
			logger.Error("maillage : adresses non publiées", "dossier", o.public, "err", err)
			return false
		}
		return true
	}
	if !appliquer() {
		return 1
	}
	dejaRefusees := map[string]bool{}
	for {
		// Un portail injoignable ne change rien au cluster en service.
		change, refus, err := local.Synchroniser(ctx, boite)
		if err != nil && ctx.Err() == nil {
			logger.Warn("maillage : échange avec le portail impossible", "err", err)
		}
		for _, r := range refus {
			if !dejaRefusees[r.Error()] && len(dejaRefusees) < 100 {
				dejaRefusees[r.Error()] = true
				logger.Warn("maillage : annonce du portail ignorée", "motif", r)
			}
		}
		if change {
			appliquer()
		}
		if !pause(ctx, o.periode) {
			return 0
		}
	}
}

func cible(hote, port string) string {
	if hote == "" {
		return ""
	}
	return net.JoinHostPort(hote, port)
}

// pause attend d ; false si ctx est annulé.
func pause(ctx context.Context, d time.Duration) bool {
	select {
	case <-ctx.Done():
		return false
	case <-time.After(d):
		return true
	}
}

// optionsEtcdMaillage fait passer etcd par le tunnel : l'adresse annoncée et les
// pairs viennent du maillage, qui les a authentifiés, et non du portail.
func optionsEtcdMaillage(o *bootstrap.Options, dossier string) error {
	v, err := maillage.LireVue(dossier)
	if err != nil {
		return err
	}
	o.URLClient = "http://" + v.Adresse(maillage.BaseEtcdClient, v.Numero)
	o.URLPair = "http://" + v.Adresse(maillage.BaseEtcdPair, v.Numero)
	o.Pairs = nil
	for _, n := range v.Pairs {
		o.Pairs = append(o.Pairs, v.Adresse(maillage.BaseEtcdClient, n))
	}
	return nil
}
