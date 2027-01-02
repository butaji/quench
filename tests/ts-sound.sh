#!/bin/sh
set -eu
case $0 in */*) cd "${0%/*}/.." ;; *) cd .. ;; esac

Q="${QUENCH:-./target/quench}"
TMP="${TMPDIR:-/tmp}/quench-ts-sound-$$"
mkdir -p "$TMP"
trap 'rm -rf "$TMP"' EXIT

# 1. Positive TypeScript execution across noj, def, and aot
cat > "$TMP/ok.ts" << 'EOF'
export interface Product {
  readonly id: number;
  readonly name: string;
}
type Id = number | null;
function make(id: number, name: string = "Widget"): Product {
  return { id, name };
}
const at = <T>(items: readonly T[], i: number): T => items[i]!;
const items: readonly Product[] = [make(1, "Lamp"), make(2, "Case")];
const found: Product = at(items, 0);
const msg: string = `${found.id}:${found.name}`;
const x: Id = null;
console.log(msg, x ?? 99);
EOF

out_noj=$("$Q" --no-jit "$TMP/ok.ts")
[ "$out_noj" = "1:Lamp 99" ] || { echo "FAIL noj: $out_noj" >&2; exit 1; }
out_def=$("$Q" "$TMP/ok.ts")
[ "$out_def" = "1:Lamp 99" ] || { echo "FAIL def: $out_def" >&2; exit 1; }
"$Q" aot "$TMP/ok.ts" "$TMP/ok.aot"
case "$(uname -s)" in Darwin) codesign -fs - "$TMP/ok.aot" 2>/dev/null || true ;; esac
out_aot=$("$TMP/ok.aot")
[ "$out_aot" = "1:Lamp 99" ] || { echo "FAIL aot: $out_aot" >&2; exit 1; }

# 2. Negative soundness checks (must be rejected with non-zero exit)
reject() {
  name=$1
  src=$2
  printf '%s\n' "$src" > "$TMP/$name.ts"
  if "$Q" --no-jit "$TMP/$name.ts" >/dev/null 2>"$TMP/$name.err"; then
    echo "FAIL expected rejection for $name" >&2
    exit 1
  fi
  grep -q "TypeError" "$TMP/$name.err" || { echo "FAIL missing TypeError for $name: $(cat "$TMP/$name.err")" >&2; exit 1; }
}

reject init_mismatch 'const x: number = "oops"; console.log(x);'
reject null_to_num 'const y: number = null; console.log(y);'
reject bad_cast_str_num 'const z = "abc" as number; console.log(z);'
reject bad_cast_num_str 'const w = 123 as string; console.log(w);'
reject reassign_mismatch 'let x: number = 1; x = "bad"; console.log(x);'
reject var_to_var_mismatch 'const s: string = "hi"; const n: number = s; console.log(n);'
reject return_mismatch 'function f(): number { return "nope"; } console.log(f());'
reject call_arity_mismatch 'function add(a: number, b: number): number { return a + b; } console.log(add(1));'
reject call_arg_mismatch 'function add(a: number, b: number): number { return a + b; } console.log(add(1, "two"));'

echo "ts-sound: all checks passed (noj, def, aot + 9 soundness rejections)"
