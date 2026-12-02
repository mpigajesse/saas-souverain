//go:build unix

package main

import "syscall"

// executer remplace le processus courant par la commande de l'application.
//
// Exécuter cette commande est la raison d'être du lanceur : elle vient du
// compose généré par le portail à partir du manifeste validé (commande
// d'origine de l'image de l'éditeur, décision D-05c : pas de filtrage), et
// syscall.Exec la reçoit en tableau d'arguments, sans shell ni interprétation.
func executer(chemin string, argv, env []string) error {
	return syscall.Exec(chemin, argv, env) // #nosec G702 -- commande de l'application, exécution voulue (voir ci-dessus)
}
