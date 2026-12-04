package portail

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"strings"
)

// BoiteMaillage échange les annonces du maillage WireGuard (F2b) par le
// portail : clés publiques et adresses locales des machines, scellées par le
// code de cluster que le portail ignore. Implémente maillage.Boite.
type BoiteMaillage struct{ *Client }

// Lister rend les annonces du tenant (GET /api/devices/maillage/).
func (b BoiteMaillage) Lister(ctx context.Context) ([]string, error) {
	return b.echanger(ctx, http.MethodGet, nil)
}

// Publier pose ou remplace l'annonce de la machine de cette clé publique
// (POST /api/devices/maillage/) et rend la liste à jour.
func (b BoiteMaillage) Publier(ctx context.Context, cle, annonce string) ([]string, error) {
	corps, err := json.Marshal(map[string]string{"cle": cle, "annonce": annonce})
	if err != nil {
		return nil, err
	}
	return b.echanger(ctx, http.MethodPost, corps)
}

func (b BoiteMaillage) echanger(ctx context.Context, methode string, corps []byte) ([]string, error) {
	req, err := http.NewRequestWithContext(ctx, methode, b.Base+"/api/devices/maillage/", bytes.NewReader(corps))
	if err != nil {
		return nil, err
	}
	req.Header.Set("Authorization", "Bearer "+b.Jeton)
	req.Header.Set("Content-Type", "application/json")
	resp, err := b.HTTP.Do(req)
	if err != nil {
		return nil, fmt.Errorf("portail injoignable : %w", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		reponse, _ := io.ReadAll(io.LimitReader(resp.Body, 1<<12))
		return nil, fmt.Errorf("portail : statut %d : %s", resp.StatusCode, strings.TrimSpace(string(reponse)))
	}
	var r struct {
		Annonces []string `json:"annonces"`
	}
	if err := json.NewDecoder(io.LimitReader(resp.Body, 1<<20)).Decode(&r); err != nil {
		return nil, fmt.Errorf("réponse du portail illisible : %w", err)
	}
	return r.Annonces, nil
}
