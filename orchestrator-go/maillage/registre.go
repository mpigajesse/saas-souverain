package maillage

import (
	"cmp"
	"errors"
	"fmt"
	"slices"
)

// ErrComplet : plus aucun numéro de machine libre.
var ErrComplet = errors.New("plus de numéro de machine disponible dans le maillage")

// Registre est la liste des machines que celle-ci a acceptées. Ce qui y est
// entré n'en sort pas et ne change pas de numéro sur la foi du portail : il ne
// peut pas couper un cluster en service en cessant d'en lister une machine.
type Registre struct {
	code     Code
	soi      ClePublique
	machines map[ClePublique]Machine
	annonces map[ClePublique]string // conservées pour l'état local
}

// NouveauRegistre prépare un registre vide pour la machine de clé soi.
func NouveauRegistre(code Code, soi ClePublique) *Registre {
	return &Registre{code: code, soi: soi, machines: map[ClePublique]Machine{}, annonces: map[ClePublique]string{}}
}

// Integrer ajoute ou met à jour les machines annoncées. Elle rend true si le
// registre a changé, et le motif de chaque refus.
func (r *Registre) Integrer(annonces []string) (bool, []error) {
	change := false
	var refus []error
	for _, a := range annonces {
		m, err := r.code.Verifier(a)
		if err != nil {
			refus = append(refus, err)
			continue
		}
		if m.Cle == r.soi || m.Revision < 1 {
			continue // elle-même, ou numéro réservé mais pas encore confirmé
		}
		connue, deja := r.machines[m.Cle]
		if deja && m.Revision <= connue.Revision {
			continue // ancienne annonce rejouée, ou déjà intégrée
		}
		if deja && m.Numero != connue.Numero {
			refus = append(refus, fmt.Errorf("%w : %s a changé de numéro (%d → %d)", ErrAnnonceRefusee, m.Nom, connue.Numero, m.Numero))
			continue
		}
		if occupant, pris := r.parNumero(m.Numero); pris && occupant.Cle != m.Cle {
			refus = append(refus, fmt.Errorf("%w : le numéro %d de %s est celui de %s", ErrAnnonceRefusee, m.Numero, m.Nom, occupant.Nom))
			continue
		}
		r.machines[m.Cle] = m
		r.annonces[m.Cle] = a
		change = true
	}
	return change, refus
}

func (r *Registre) parNumero(n int) (Machine, bool) {
	for _, m := range r.machines {
		if m.Numero == n {
			return m, true
		}
	}
	return Machine{}, false
}

// Pairs rend les machines acceptées, triées par numéro.
func (r *Registre) Pairs() []Machine {
	out := make([]Machine, 0, len(r.machines))
	for _, m := range r.machines {
		out = append(out, m)
	}
	slices.SortFunc(out, func(a, b Machine) int { return cmp.Compare(a.Numero, b.Numero) })
	return out
}

// Annonces rend les annonces des machines acceptées, pour l'état local.
func (r *Registre) Annonces() []string {
	var out []string
	for _, m := range r.Pairs() {
		out = append(out, r.annonces[m.Cle])
	}
	return out
}

// choisirNumero rend le numéro que la machine soi doit porter, d'après la liste
// du portail, qui range chaque annonce à l'instant de sa dernière modification.
// Elle garde le numéro de son annonce si aucune annonce ANTÉRIEURE ne le porte,
// sinon elle prend le plus petit libre. Deux machines installées en même temps
// finissent donc avec des numéros distincts. Les annonces faites avec un autre
// code ne comptent pas.
func choisirNumero(code Code, soi ClePublique, annonces []string) (int, error) {
	pris := map[int]bool{}
	voulu := 0
	for _, a := range annonces {
		m, err := code.Verifier(a)
		if err != nil {
			continue
		}
		if m.Cle != soi {
			pris[m.Numero] = true
		} else if !pris[m.Numero] {
			voulu = m.Numero
		}
	}
	if voulu != 0 {
		return voulu, nil
	}
	for n := 1; n <= NumeroMax; n++ {
		if !pris[n] {
			return n, nil
		}
	}
	return 0, ErrComplet
}

// trier compte les annonces des AUTRES machines : celles faites avec ce code,
// et les étrangères.
func trier(code Code, soi ClePublique, annonces []string) (authentiques, etrangeres int) {
	for _, a := range annonces {
		m, err := code.Verifier(a)
		switch {
		case err != nil:
			etrangeres++
		case m.Cle != soi:
			authentiques++
		}
	}
	return authentiques, etrangeres
}
