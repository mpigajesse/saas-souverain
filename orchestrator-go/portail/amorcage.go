package portail

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"strings"
)

// Actions décidées par le portail pour une machine qui s'installe (ADR-012).
const (
	ActionFonder    = "fonder"
	ActionRejoindre = "rejoindre"
	ActionAttendre  = "attendre"
)

// ErrSansAmorcage : portail antérieur à ADR-012, qui ne connaît pas la route.
var ErrSansAmorcage = errors.New("le portail ne désigne pas de premier serveur (version antérieure à ADR-012)")

// ErrRefus : refus définitif du portail (licence, jeton). Réessayer aussitôt
// donnerait la même réponse.
var ErrRefus = errors.New("installation refusée par le portail")

// Decision du portail : fonder le cluster ou le rejoindre.
type Decision struct {
	Action         string   `json:"action"`
	Pairs          []string `json:"pairs"`
	PremierServeur bool     `json:"premier_serveur"` // cette machine génère la DEK
}

// Amorcer demande au portail si cette machine fonde le cluster ou le rejoint
// (POST /api/devices/amorcage/). Le portail ne désigne qu'un fondateur par
// tenant, même si plusieurs machines s'installent en même temps.
func (c *Client) Amorcer(ctx context.Context, ip, hostname, genre string) (Decision, error) {
	corps, err := json.Marshal(map[string]string{"adresse": ip, "hostname": hostname, "node_kind": genre})
	if err != nil {
		return Decision{}, err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, c.Base+"/api/devices/amorcage/", bytes.NewReader(corps))
	if err != nil {
		return Decision{}, err
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Authorization", "Bearer "+c.Jeton)
	resp, err := c.HTTP.Do(req)
	if err != nil {
		return Decision{}, fmt.Errorf("portail injoignable : %w", err)
	}
	defer resp.Body.Close()
	switch resp.StatusCode {
	case http.StatusOK:
	case http.StatusNotFound, http.StatusMethodNotAllowed:
		return Decision{}, ErrSansAmorcage
	case http.StatusForbidden:
		var refus struct {
			Raison  string `json:"reason"`
			Message string `json:"message"`
		}
		// Sans motif, c'est un ancien portail : l'URL y tombe sur la fiche
		// d'une machine (`/api/devices/<id>/`), réservée à l'éditeur.
		if json.NewDecoder(io.LimitReader(resp.Body, 1<<12)).Decode(&refus) == nil && refus.Raison != "" {
			return Decision{}, fmt.Errorf("%w : %s (%s)", ErrRefus, refus.Message, refus.Raison)
		}
		return Decision{}, ErrSansAmorcage
	default:
		reponse, _ := io.ReadAll(io.LimitReader(resp.Body, 1<<12))
		return Decision{}, fmt.Errorf("portail : statut %d : %s", resp.StatusCode, strings.TrimSpace(string(reponse)))
	}
	var d Decision
	if err := json.NewDecoder(io.LimitReader(resp.Body, 1<<20)).Decode(&d); err != nil {
		return Decision{}, fmt.Errorf("réponse du portail illisible : %w", err)
	}
	switch {
	case d.Action == ActionFonder, d.Action == ActionAttendre:
	case d.Action == ActionRejoindre && len(d.Pairs) > 0:
	default:
		// Jamais de création de cluster sur une réponse incomprise.
		return Decision{}, fmt.Errorf("décision du portail inattendue : %q, pairs %v", d.Action, d.Pairs)
	}
	return d, nil
}
