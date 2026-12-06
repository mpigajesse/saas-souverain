//go:build !unix

package bootstrap

import "io/fs"

// La pile ne tourne que sous Linux ; ailleurs, seule la compilation importe.
func appartient(fs.FileInfo, int, int) bool { return false }
