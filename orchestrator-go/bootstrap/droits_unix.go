//go:build unix

package bootstrap

import (
	"io/fs"
	"syscall"
)

func appartient(info fs.FileInfo, uid, gid int) bool {
	st, ok := info.Sys().(*syscall.Stat_t)
	return ok && int(st.Uid) == uid && int(st.Gid) == gid
}
