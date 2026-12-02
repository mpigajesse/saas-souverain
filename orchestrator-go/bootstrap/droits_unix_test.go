//go:build unix

package bootstrap

import (
	"os"
	"path/filepath"
	"syscall"
	"testing"
)

func TestLireProprietaire(t *testing.T) {
	p, err := LireProprietaire("/etcd-data=10003:10004")
	if err != nil || p != (Proprietaire{"/etcd-data", 10003, 10004}) {
		t.Fatalf("%+v, %v", p, err)
	}
	for _, s := range []string{"", "/d", "/d=", "/d=1", "/d=a:b", "=1:1", "/d=0:0", "/d=1:0", "/d=-1:5", "/d=1:2:3"} {
		if _, err := LireProprietaire(s); err == nil {
			t.Errorf("%q accepté", s)
		}
	}
}

func TestApproprierUnVolumeEcritParRoot(t *testing.T) {
	if os.Getuid() != 0 {
		t.Skip("exige root, comme le conteneur d'amorçage")
	}
	d := t.TempDir()
	volume, dehors := filepath.Join(d, "volume"), filepath.Join(d, "dehors")
	if err := os.MkdirAll(filepath.Join(volume, "member", "wal"), 0o700); err != nil {
		t.Fatal(err)
	}
	os.WriteFile(filepath.Join(volume, "member", "wal", "0.wal"), []byte("x"), 0o600)
	os.WriteFile(dehors, []byte("hors du volume"), 0o600)
	// Pièges laissés par un conteneur compromis.
	os.Symlink(dehors, filepath.Join(volume, "lien"))
	os.Symlink(d, filepath.Join(volume, "lien-dossier"))

	p := Proprietaire{volume, 10003, 10004}
	n, err := Approprier(p)
	if err != nil || n != 6 {
		t.Fatalf("%d modifiés, %v", n, err)
	}
	proprio := func(chemin string) (uint32, uint32) {
		info, err := os.Lstat(chemin)
		if err != nil {
			t.Fatal(err)
		}
		st := info.Sys().(*syscall.Stat_t)
		return st.Uid, st.Gid
	}
	for _, c := range []string{"", "member", "member/wal", "member/wal/0.wal", "lien"} {
		if u, g := proprio(filepath.Join(volume, c)); u != 10003 || g != 10004 {
			t.Errorf("%s : %d:%d", c, u, g)
		}
	}
	for _, c := range []string{d, dehors} {
		if u, _ := proprio(c); u != 0 {
			t.Errorf("%s, hors du volume, a changé de propriétaire", c)
		}
	}
	if info, _ := os.Stat(filepath.Join(volume, "member")); info.Mode().Perm() != 0o700 {
		t.Errorf("droits modifiés : %v", info.Mode())
	}
	if n, err := Approprier(p); n != 0 || err != nil {
		t.Errorf("second passage : %d modifiés, %v", n, err)
	}
	if _, err := Approprier(Proprietaire{filepath.Join(d, "absent"), 1, 1}); err == nil {
		t.Error("volume absent accepté")
	}
}
