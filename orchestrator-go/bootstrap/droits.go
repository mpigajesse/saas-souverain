package bootstrap

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"strconv"
	"strings"
)

// Proprietaire est un volume à remettre au compte non privilégié du conteneur
// qui s'en sert (F4b).
type Proprietaire struct {
	Dossier  string
	UID, GID int
}

// LireProprietaire lit « /dossier=uid:gid ». Root est refusé : le but est
// précisément de ne plus rien lui laisser.
func LireProprietaire(s string) (Proprietaire, error) {
	dossier, compte, _ := strings.Cut(s, "=")
	u, g, _ := strings.Cut(compte, ":")
	uid, errU := strconv.Atoi(u)
	gid, errG := strconv.Atoi(g)
	if dossier == "" || errU != nil || errG != nil || uid <= 0 || gid <= 0 {
		return Proprietaire{}, fmt.Errorf("propriétaire invalide %q (attendu /dossier=uid:gid)", s)
	}
	return Proprietaire{dossier, uid, gid}, nil
}

// Approprier remet un volume entier à son compte : les piles installées avant
// F4b ont écrit leurs données en root. Seul ce qui diffère est modifié. os.Root
// interdit de sortir du volume par un lien symbolique qu'un conteneur
// compromis y aurait laissé : `init` est le seul à tourner en root.
func Approprier(p Proprietaire) (modifies int, err error) {
	racine, err := os.OpenRoot(p.Dossier)
	if err != nil {
		return 0, err
	}
	defer racine.Close()
	err = fs.WalkDir(racine.FS(), ".", func(chemin string, _ fs.DirEntry, err error) error {
		if err == nil {
			var info fs.FileInfo
			if info, err = racine.Lstat(chemin); err == nil && !appartient(info, p.UID, p.GID) {
				if err = racine.Lchown(chemin, p.UID, p.GID); err == nil {
					modifies++
				}
			}
		}
		if errors.Is(err, fs.ErrNotExist) && chemin != "." {
			return nil // supprimé entre-temps
		}
		return err
	})
	return modifies, err
}
