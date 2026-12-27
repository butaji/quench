#!/bin/sh
# A run of Quench writes nothing to disk and keeps nothing there: sh tests/no-disk.sh BINARY. Needs strace.
q=$(realpath "$1"); d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
mkdir "$d/home" "$d/run"; cd "$d/run" || exit 1; bad=0
echo 'local t = 0; for i = 1, 3e6 do t = t + i % 7 end; assert(t > 0)' > "$d/a.lua"
for f in a.lua; do for m in "" --no-jit; do
  HOME=$d/home TMPDIR=$d/home XDG_CACHE_HOME=$d/home strace -f -qq -o "$d/calls" -e trace=open,openat,creat,mkdir,mkdirat,rename,renameat,renameat2,unlink,unlinkat,link,linkat,symlink,symlinkat,truncate "$q" $m "$d/$f" || { echo "no-disk FAIL $f $m: exit $?"; bad=1; }
  w=$(grep -E 'O_WRONLY|O_RDWR|O_CREAT|O_TMPFILE|creat\(|mkdir|rename|link(at)?\(|truncate' "$d/calls" | grep -v '"/dev/null"')
  [ -z "$w" ] || { echo "no-disk FAIL $f $m writes: $(echo "$w" | head -n 2)"; bad=1; }
done; done
[ -z "$(ls -A "$d/home" "$d/run" | grep -v :)" ] || { echo "no-disk FAIL left behind: $(ls -A "$d/home" "$d/run")"; bad=1; }
[ $bad = 0 ] && echo "no-disk: nothing is written to disk"
exit $bad
