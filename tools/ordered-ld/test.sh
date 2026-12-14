#!/usr/bin/env bash
# Exercise the ordered linker with a real change of Rust-style crate hash.
set -euo pipefail
driver=$(realpath "$(dirname "$0")/cc")
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cd "$work"
export REAL_CC=$(command -v cc)
cat >cc <<'DRIVER'
#!/usr/bin/env bash
echo link >>calls
exec "$REAL_CC" "$@"
DRIVER
chmod +x cc
export PATH="$work:$PATH"
flags=(-fuse-ld=lld -ffunction-sections -o app)
if ! command -v ld.lld >/dev/null; then
    flags+=("-B$(rustc --print target-libdir)/../bin/gcc-ld/")
fi
printf 'Cs_second\nCs_first\n' >trained
link() {
    local hash=$1 passes=$2
    printf 'int Cs%s_first(void){return 1;} int Cs%s_second(void){return 2;} int main(void){return 0;}\n' "$hash" "$hash" >app.c
    : >calls
    "$driver" "${flags[@]}" app.c -Wl,--symbol-ordering-file=trained
    test "$(wc -l <calls)" -eq "$passes"
    printf 'Cs%s_second\nCs%s_first\n' "$hash" "$hash" | cmp - app.order
    nm -n app | awk '/ Cs.*_second$/ { second=NR } / Cs.*_first$/ { first=NR } END { exit !(second && second < first) }'
}
link abc 2
link abc 1
link def 2
link def 1
