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

# One trained name can match several spellings. Keep every hit in byte order,
# even when the input declares them in reverse and the training repeats a name.
printf 'Cs_second\nCs_first\nCs_second\n' >trained
cat >app.c <<'C'
int Csz_second(void){return 3;}
int Csa_second(void){return 2;}
int Csb_first(void){return 1;}
int main(void){return 0;}
C
"$driver" "${flags[@]}" app.c -Wl,--symbol-ordering-file=trained
printf 'Csa_second\nCsz_second\nCsb_first\n' | cmp - app.order

# The same trained data group can lose a member and gain it again. Resolve
# from each link, including the link that emits a map for retraining.
root=$(realpath "$(dirname "$driver")/../..")
CARGO_MANIFEST_DIR="$root/crates/quench" rustc --edition 2021 "$root/crates/quench/build.rs" -o projector
rustc --edition 2021 --test "$root/crates/layout_projection.rs" -o projection-tests
./projection-tests
mkdir -p quench/link
layout="$work/quench/link/x86_64-linux.ld"
cat >"$layout" <<'LD'
OVERWRITE_SECTIONS {
.data.rel.ro : { *(
.data.rel.ro.missing
) *(.data.rel.ro .data.rel.ro.*) }
.rodata : { *(
.rodata.second.llvm.*
) *(
.rodata.middle
) *(
.rodata.first
) *(.rodata .rodata.*) }
}
LD
cat >data.c <<'C'
const int first __attribute__((section(".rodata.first"))) = 1;
#ifdef MIDDLE
const int middle __attribute__((section(".rodata.middle"))) = 2;
#endif
const int second __attribute__((section(".rodata.second.llvm.1"))) = 3;
C
for change in -UMIDDLE -DMIDDLE; do
    cc "$change" -c data.c -o data.o
    link_args=("${flags[@]}" app.c data.o -Wl,--symbol-ordering-file=trained "-Wl,-T,$layout")
    env -u QUENCH_LAYOUT_PROJECTOR "$driver" "${link_args[@]}"
    cp app reference
    QUENCH_LAYOUT_PROJECTOR="$work/projector" "$driver" "${link_args[@]}" -Wl,-Map=final.map
    cmp app reference
    grep -Fq ':(.rodata.second.llvm.1)' final.map
    nm -n app | awk '/ second$/ { second=NR } / first$/ { first=NR } END { exit !(second && second < first) }'
done
