package maillage

import (
	"context"
	"crypto/ecdh"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"log/slog"
	"net"
	"net/netip"
	"strconv"
	"strings"
	"sync"
	"time"

	"golang.zx2c4.com/wireguard/conn"
	"golang.zx2c4.com/wireguard/device"
	"golang.zx2c4.com/wireguard/tun/netstack"
)

// Le tunnel vit en entier dans ce processus (pile TCP en espace utilisateur) :
// ni module noyau, ni interface réseau, ni capacité NET_ADMIN, et le même
// comportement sous Linux et dans Docker Desktop.
//
// Les autres conteneurs de la machine ne voient que des ports TCP ordinaires.
// Chaque service d'une machine a le même nom sur toutes : `<hôte du
// maillage>:<base du service + numéro de la machine>`. « amane-maillage:22002 »
// désigne partout l'etcd (pair) de la machine 2 — y compris sur la machine 2,
// où il mène directement au conteneur local. C'est cette adresse que publient
// etcd et Patroni.
const (
	// PortUDP est le seul port ouvert sur le réseau de la PME.
	PortUDP = 51820

	BaseEtcdClient = 21000
	BaseEtcdPair   = 22000
	BasePostgreSQL = 23000
	BasePatroni    = 24000

	// Paquets assez petits pour passer dans un réseau déjà encapsulé (Tailscale :
	// 1280 octets, moins les 60 de l'en-tête WireGuard sur IPv4).
	mtu              = 1200
	delaiConnexion   = 5 * time.Second
	attenteFermeture = 60 * time.Second

	// Une machine dont rien n'arrive pendant silencePerdue, alors que les deux
	// s'échangent un ping par seconde, est tenue pour perdue.
	periodeSurveillance = time.Second
	silencePerdue       = 3 * time.Second
)

// pair est une machine reliée et ce que la surveillance sait d'elle.
type pair struct {
	Machine
	ping   net.Conn // vers elle, dans le tunnel ; nul si c'est elle qui interroge
	recus  uint64   // octets authentifiés reçus d'elle
	vue    time.Time
	perdue bool // a été jointe, puis s'est tue
}

// Service est un port d'un conteneur local ouvert aux autres machines du
// maillage, et à elles seules.
type Service struct {
	Base  int    // base du port (une des constantes Base*)
	Cible string // hôte:port du conteneur local ; vide : pas sur cette machine
}

// Tunnel est le maillage en marche sur cette machine.
type Tunnel struct {
	code     Code
	soi      Machine
	services []Service
	ecoute   string // adresse d'écoute des ports locaux
	logger   *slog.Logger

	appareil *device.Device
	reseau   *netstack.Net
	ctx      context.Context
	arreter  context.CancelFunc
	taches   sync.WaitGroup

	mu        sync.Mutex
	pairs     map[ClePublique]*pair
	ecouteurs []net.Listener
	ouvertes  map[net.Conn]ClePublique // machine au bout ; nulle : celle-ci
	ferme     bool
}

func adresseVirtuelle(numero int) netip.Addr {
	return netip.AddrFrom4([4]byte{10, 10, 1, byte(numero)}) // #nosec G115 -- numéro validé, 1..254
}

// Ouvrir démarre le tunnel de la machine soi. `ecoute` est l'adresse sur
// laquelle les conteneurs locaux joignent le maillage ("" : toutes).
func Ouvrir(code Code, cle *ecdh.PrivateKey, soi Machine, services []Service, ecoute string, logger *slog.Logger) (*Tunnel, error) {
	if err := soi.valider(); err != nil {
		return nil, err
	}
	if ClePublique(cle.PublicKey().Bytes()) != soi.Cle {
		return nil, errors.New("la clé privée ne correspond pas à la machine annoncée")
	}
	tun, reseau, err := netstack.CreateNetTUN([]netip.Addr{adresseVirtuelle(soi.Numero)}, nil, mtu)
	if err != nil {
		return nil, fmt.Errorf("pile réseau du maillage : %w", err)
	}
	t := &Tunnel{
		code: code, soi: soi, services: services, ecoute: ecoute, logger: logger,
		reseau: reseau, pairs: map[ClePublique]*pair{}, ouvertes: map[net.Conn]ClePublique{},
	}
	t.ctx, t.arreter = context.WithCancel(context.Background())
	t.appareil = device.NewDevice(tun, conn.NewDefaultBind(), &device.Logger{
		Verbosef: device.DiscardLogf,
		Errorf:   func(f string, a ...any) { logger.Warn("wireguard", "detail", fmt.Sprintf(f, a...)) },
	})
	if err := t.appareil.IpcSet(fmt.Sprintf("private_key=%s\nlisten_port=%d\n",
		hex.EncodeToString(cle.Bytes()), soi.Adresse.Port())); err != nil {
		t.Fermer()
		return nil, fmt.Errorf("configuration de WireGuard : %w", err)
	}
	if err := t.appareil.Up(); err != nil {
		t.Fermer()
		return nil, fmt.Errorf("port UDP %d : %w", soi.Adresse.Port(), err)
	}
	if err := t.ouvrirPorts(); err != nil {
		t.Fermer()
		return nil, err
	}
	t.taches.Add(1)
	go func() {
		defer t.taches.Done()
		ticker := time.NewTicker(periodeSurveillance)
		defer ticker.Stop()
		for {
			select {
			case <-t.ctx.Done():
				return
			case maintenant := <-ticker.C:
				t.surveiller(maintenant)
			}
		}
	}()
	return t, nil
}

// ouvrirPorts ouvre, pour chaque service de cette machine, son port dans le
// tunnel (les autres machines) et son port local (les conteneurs d'ici).
func (t *Tunnel) ouvrirPorts() error {
	for _, s := range t.services {
		if s.Cible == "" {
			continue
		}
		cible := s.Cible
		versLocal := func(ctx context.Context) (net.Conn, error) {
			var d net.Dialer
			return d.DialContext(ctx, "tcp", cible)
		}
		l, err := t.reseau.ListenTCPAddrPort(netip.AddrPortFrom(adresseVirtuelle(t.soi.Numero), uint16(s.Base))) // #nosec G115 -- constantes Base*
		if err != nil {
			return fmt.Errorf("port %d dans le tunnel : %w", s.Base, err)
		}
		if err := t.servir(l, versLocal, cible, t.machineA); err != nil {
			return err
		}
		if err := t.ouvrirPortLocal(s.Base+t.soi.Numero, versLocal, cible, ClePublique{}); err != nil {
			return err
		}
	}
	return nil
}

func (t *Tunnel) ouvrirPortLocal(port int, joindre func(context.Context) (net.Conn, error), vers string, chez ClePublique) error {
	l, err := net.Listen("tcp", net.JoinHostPort(t.ecoute, fmt.Sprint(port)))
	if err != nil {
		return fmt.Errorf("port local %d : %w", port, err)
	}
	return t.servir(l, joindre, vers, func(net.Addr) ClePublique { return chez })
}

// machineA rend la machine qui parle depuis cette adresse du tunnel. WireGuard ne
// laisse une machine émettre qu'avec la sienne (allowed_ip).
func (t *Tunnel) machineA(adresse net.Addr) ClePublique {
	ap, err := netip.ParseAddrPort(adresse.String())
	if err != nil {
		return ClePublique{}
	}
	t.mu.Lock()
	defer t.mu.Unlock()
	for cle, p := range t.pairs {
		if adresseVirtuelle(p.Numero) == ap.Addr().Unmap() {
			return cle
		}
	}
	return ClePublique{}
}

// Relier ajoute ou met à jour les machines du maillage. Une machine inchangée
// n'est pas touchée : son tunnel et l'adresse apprise restent en place.
func (t *Tunnel) Relier(machines []Machine) error {
	var erreurs []error
	for _, m := range machines {
		if m.Cle == t.soi.Cle {
			continue
		}
		t.mu.Lock()
		connue, deja := t.pairs[m.Cle]
		t.mu.Unlock()
		if deja && connue.Adresse == m.Adresse && connue.Numero == m.Numero {
			continue
		}
		if err := t.relierUne(m, !deja); err != nil {
			erreurs = append(erreurs, fmt.Errorf("machine %s : %w", m.Nom, err))
		}
	}
	return errors.Join(erreurs...)
}

func (t *Tunnel) relierUne(m Machine, nouvelle bool) error {
	if err := m.valider(); err != nil {
		return err
	}
	psk, err := t.code.clePrepartagee(t.soi.Cle, m.Cle)
	if err != nil {
		return err
	}
	var b strings.Builder
	fmt.Fprintf(&b, "public_key=%s\n", hex.EncodeToString(m.Cle[:]))
	fmt.Fprintf(&b, "preshared_key=%s\n", hex.EncodeToString(psk))
	fmt.Fprintf(&b, "endpoint=%s\n", m.Adresse)
	// Une machine ne peut émettre qu'avec sa propre adresse dans le tunnel.
	fmt.Fprintf(&b, "replace_allowed_ips=true\nallowed_ip=%s/32\n", adresseVirtuelle(m.Numero))
	if err := t.appareil.IpcSet(b.String()); err != nil {
		return err
	}
	p := &pair{Machine: m}
	if nouvelle {
		// Une seule des deux machines interroge l'autre, dont la réponse suffit à
		// chacune : quand les deux ouvrent le tunnel au même instant, leurs
		// poignées de main se croisent, échouent et ne reprennent que 5 s plus tard.
		if t.soi.Numero < m.Numero {
			if p.ping, err = t.reseau.DialPingAddr(adresseVirtuelle(t.soi.Numero), adresseVirtuelle(m.Numero)); err != nil {
				return err
			}
		}
		for _, s := range t.services {
			cible := netip.AddrPortFrom(adresseVirtuelle(m.Numero), uint16(s.Base)) // #nosec G115 -- constantes Base*
			err := t.ouvrirPortLocal(s.Base+m.Numero, func(ctx context.Context) (net.Conn, error) {
				return t.reseau.DialContextTCPAddrPort(ctx, cible)
			}, m.Nom, m.Cle)
			if err != nil {
				return err
			}
		}
	}
	t.mu.Lock()
	if connue := t.pairs[m.Cle]; connue != nil {
		connue.Machine = m
	} else {
		t.pairs[m.Cle] = p
	}
	t.mu.Unlock()
	t.logger.Info("maillage : machine reliée", "nom", m.Nom, "numero", m.Numero, "adresse", m.Adresse)
	return nil
}

// surveiller interroge les machines et traite celles qui se taisent. Les
// conteneurs d'ici parlent à ce processus, toujours vivant : sans cela, une
// machine éteinte leur paraîtrait connectée mais muette, et ils attendraient
// leurs propres délais avant de se tourner vers une autre (etcd, HAProxy) ou de
// cesser de l'attendre (PostgreSQL et sa réplique synchrone). Les connexions sont
// donc coupées dans les deux sens : vers elle et venues d'elle.
func (t *Tunnel) surveiller(maintenant time.Time) {
	etat, err := t.appareil.IpcGet()
	if err != nil {
		return
	}
	recus := octetsRecus(etat)
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.ferme {
		return
	}
	for cle, p := range t.pairs {
		if n := recus[cle]; n != p.recus {
			p.recus, p.vue = n, maintenant
			if p.perdue {
				p.perdue = false
				t.logger.Info("maillage : machine de nouveau jointe", "nom", p.Nom)
			}
		}
		if maintenant.Sub(p.vue) > silencePerdue { // immense si jamais vue
			if !p.perdue && !p.vue.IsZero() {
				p.perdue = true
				t.logger.Warn("maillage : machine perdue, connexions coupées", "nom", p.Nom)
				for c, chez := range t.ouvertes {
					if chez == cle {
						c.Close()
					}
				}
			}
			t.renouer(cle, p)
		}
		if p.ping != nil {
			// Écho ICMP ; l'identifiant et la somme de contrôle sont posés par la
			// pile. La réponse n'est pas lue : elle compte dans les octets reçus.
			_, _ = p.ping.Write([]byte{8, 0, 0, 0, 0, 0, 0, 0})
		}
	}
}

// renouer prépare une nouvelle poignée de main avec une machine silencieuse :
// redémarrée, elle a oublié les clés de session ; et l'adresse apprise par
// WireGuard peut avoir disparu (relais local de Docker Desktop, bail DHCP).
func (t *Tunnel) renouer(cle ClePublique, p *pair) {
	if err := t.appareil.IpcSet(fmt.Sprintf("public_key=%s\nupdate_only=true\nendpoint=%s\n",
		hex.EncodeToString(cle[:]), p.Adresse)); err != nil {
		t.logger.Warn("maillage : adresse non rétablie", "nom", p.Nom, "err", err)
	}
	if d := t.appareil.LookupPeer(device.NoisePublicKey(cle)); d != nil && p.ping != nil {
		d.ExpireCurrentKeypairs()
	}
}

// octetsRecus lit, dans l'état rendu par WireGuard, les octets reçus de chaque
// machine ; seuls les paquets authentifiés y comptent.
func octetsRecus(etat string) map[ClePublique]uint64 {
	out := map[ClePublique]uint64{}
	var cle ClePublique
	for _, ligne := range strings.Split(etat, "\n") {
		champ, valeur, _ := strings.Cut(ligne, "=")
		switch champ {
		case "public_key":
			b, err := hex.DecodeString(valeur)
			if err != nil || len(b) != len(cle) {
				return out
			}
			cle = ClePublique(b)
		case "rx_bytes":
			if n, err := strconv.ParseUint(valeur, 10, 64); err == nil {
				out[cle] = n
			}
		}
	}
	return out
}

// servir relaie chaque connexion reçue par l vers la connexion que rend joindre.
// machineDe dit, d'après l'adresse du client, quelle machine est à l'autre bout.
func (t *Tunnel) servir(l net.Listener, joindre func(context.Context) (net.Conn, error), vers string, machineDe func(net.Addr) ClePublique) error {
	t.mu.Lock()
	defer t.mu.Unlock()
	if t.ferme {
		l.Close()
		return net.ErrClosed
	}
	t.ecouteurs = append(t.ecouteurs, l)
	t.taches.Add(1)
	go func() {
		defer t.taches.Done()
		for {
			entree, err := l.Accept()
			if err != nil {
				if t.ctx.Err() != nil || errors.Is(err, net.ErrClosed) {
					return
				}
				t.logger.Warn("maillage : connexion non acceptée", "vers", vers, "err", err)
				select {
				case <-t.ctx.Done():
					return
				case <-time.After(100 * time.Millisecond):
				}
				continue
			}
			t.taches.Add(1)
			go func() {
				defer t.taches.Done()
				t.relayer(entree, joindre, vers, machineDe(entree.RemoteAddr()))
			}()
		}
	}()
	return nil
}

func (t *Tunnel) relayer(entree net.Conn, joindre func(context.Context) (net.Conn, error), vers string, chez ClePublique) {
	defer entree.Close()
	if !t.suivre(entree, chez) {
		// Machine perdue : une coupure franche, que le client voit tout de suite
		// (le tunnel local, lui, répond toujours).
		if c, ok := entree.(*net.TCPConn); ok {
			_ = c.SetLinger(0)
		}
		return
	}
	defer t.oublier(entree)
	ctx, annuler := context.WithTimeout(t.ctx, delaiConnexion)
	sortie, err := joindre(ctx)
	annuler()
	if err != nil {
		// Fermer aussitôt : le client voit un service injoignable, comme s'il
		// l'avait appelé directement.
		t.logger.Debug("maillage : service injoignable", "vers", vers, "err", err)
		return
	}
	defer sortie.Close()
	if !t.suivre(sortie, chez) {
		return
	}
	defer t.oublier(sortie)

	fini := make(chan struct{}, 2)
	copier := func(dst, src net.Conn) {
		_, _ = io.Copy(dst, src)
		// Fin d'un sens : l'autre peut encore avoir à répondre.
		if c, ok := dst.(interface{ CloseWrite() error }); ok {
			_ = c.CloseWrite()
		}
		fini <- struct{}{}
	}
	go copier(sortie, entree)
	go copier(entree, sortie)
	<-fini
	// Une machine disparue ne ferme jamais son côté : sans cette borne, chaque
	// connexion interrompue resterait en mémoire.
	select {
	case <-fini:
	case <-time.After(attenteFermeture):
	case <-t.ctx.Done():
	}
}

func (t *Tunnel) suivre(c net.Conn, chez ClePublique) bool {
	t.mu.Lock()
	defer t.mu.Unlock()
	if p := t.pairs[chez]; t.ferme || (p != nil && p.perdue) {
		return false
	}
	t.ouvertes[c] = chez
	return true
}

func (t *Tunnel) oublier(c net.Conn) {
	t.mu.Lock()
	defer t.mu.Unlock()
	delete(t.ouvertes, c)
}

// Fermer arrête le tunnel et coupe toutes ses connexions.
func (t *Tunnel) Fermer() {
	t.mu.Lock()
	if t.ferme {
		t.mu.Unlock()
		return
	}
	t.ferme = true
	t.arreter()
	for _, l := range t.ecouteurs {
		l.Close()
	}
	for c := range t.ouvertes {
		c.Close()
	}
	t.mu.Unlock()
	t.taches.Wait()
	t.appareil.Close()
}
