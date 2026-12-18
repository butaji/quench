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
# The constant data follows the hot code that reads it. The hot function's table lands before the
# cold function's table, which the object order alone would place first. The marker is consumed
# by the driver, so an unprojected link (no projector) must still link and keep the object order.
cat >data.c <<'C'
const int cold_table[4] __attribute__((section(".rodata.cold_table"))) = {1, 2, 3, 4};
const int hot_table[4] __attribute__((section(".rodata.hot_table"))) = {5, 6, 7, 8};
int hot_fn(void) { const int *p = hot_table; __asm__ volatile("" : "+r"(p)); return p[1]; }
int cold_fn(void) { const int *p = cold_table; __asm__ volatile("" : "+r"(p)); return p[1]; }
int main(void) { return hot_fn() + cold_fn() == 8 ? 0 : 1; }
C
printf 'hot_fn\n' >hot
data_args=("${flags[@]}" data.c -Wl,--symbol-ordering-file=hot -Wl,--quench-data-order)
env -u QUENCH_LAYOUT_PROJECTOR "$driver" "${data_args[@]}"
./app
nm -n app | awk '/ cold_table$/ { cold=NR } / hot_table$/ { hot=NR } END { exit !(cold && cold < hot) }'
QUENCH_LAYOUT_PROJECTOR="$work/projector" "$driver" "${data_args[@]}" -Wl,-Map=final.map
./app
grep -Fq ':(.rodata.hot_table)' final.map
nm -n app | awk '/ hot_table$/ { hot=NR } / cold_table$/ { cold=NR } END { exit !(hot && hot < cold) }'

# Separate object files: `a.o` precedes `b.o` on the link line, yet `b.o`'s small rank-0
# table must precede `a.o`'s rank-1 table, while `b.o`'s 64 KiB blob trails small ranked data.
cat >a.c <<'C'
const int cold_table[4] __attribute__((section(".rodata.cold_table"))) = {1, 2, 3, 4};
const int second_table[4] __attribute__((section(".rodata.second_table"))) = {5, 6, 7, 8};
int cold_fn(void) { const int *p = cold_table; __asm__ volatile("" : "+r"(p)); return p[0]; }
int second_fn(void) { const int *p = second_table; __asm__ volatile("" : "+r"(p)); return p[1]; }
C
cat >b.c <<'C'
const int first_table[4] __attribute__((section(".rodata.first_table"))) = {9, 10, 11, 12};
const int big_table[16384] __attribute__((section(".rodata.big_table"))) = {13};
extern int cold_fn(void);
extern int second_fn(void);
int first_fn(void) {
    const int *p = first_table;
    const int *b = big_table;
    __asm__ volatile("" : "+r"(p), "+r"(b));
    return p[0] + b[0];
}
int main(void) { return first_fn() + second_fn() + cold_fn() == 29 ? 0 : 1; }
C
"$REAL_CC" -c -O2 -ffunction-sections -fdata-sections a.c -o a.o
"$REAL_CC" -c -O2 -ffunction-sections -fdata-sections b.c -o b.o
printf 'first_fn\nsecond_fn\n' >multi.hot
rm -f app app.order multi.map
QUENCH_LAYOUT_PROJECTOR="$work/projector" "$driver" "${flags[@]}" a.o b.o \
    -Wl,--symbol-ordering-file=multi.hot -Wl,--quench-data-order -Wl,-Map=multi.map
./app
nm -n app | awk '
    / first_table$/ { first = NR }
    / second_table$/ { second = NR }
    / big_table$/ { big = NR }
    / cold_table$/ { cold = NR }
    END { exit !(first && second && big && cold && first < second && second < big && big < cold) }
'
