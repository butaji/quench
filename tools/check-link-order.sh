#!/usr/bin/env bash
# Reports how many symbols of a trained link order still name functions in a binary.
# The order names symbols without crate hashes (`Cs_`), as tools/ordered-ld/cc resolves
# them at link time. Fails below the minimum share (percent, default 90).
#
#   tools/check-link-order.sh target/release/quench crates/quench/link/x86_64-linux.order
set -euo pipefail
binary=$1
order=$2
minimum=${3:-90}
source "$(dirname "${BASH_SOURCE[0]}")/lib/layout-symbols.sh"
trained() { layout_symbols "" "$order" | sort -u; }
present=$(comm -12 <(trained) <(nm --no-sort --defined-only --just-symbols "$binary" | layout_symbols "" | sort -u) | wc -l)
total=$(trained | wc -l)
share=$((present * 100 / total))
echo "$order: $present of $total symbols present in $binary ($share%)"
if [ "$share" -lt "$minimum" ]; then
  echo "link order is stale (below $minimum%): retrain it" >&2
  exit 1
fi
