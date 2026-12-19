# Sourced by the bench scripts (not run): the one build they share, and the path of what it built.
#   Profile: QX_PROFILE, default release-thin (no LTO: a one-line Rust edit rebuilds in ~2 s). The
#     fat-LTO `release` profile takes 80-100 s per edit; set QX_PROFILE=release only for official numbers.
#   Paths: cargo's own, from its JSON report of the build, so a script never names a stale file.
bench_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
bench_profile=${QX_PROFILE:-release-thin}

# bench_built KIND NAME [CARGO ARGS...]: builds the bin or example NAME under the profile (quiet on
# success, errors shown) and prints the path cargo built.
bench_built() {
  local kind=$1 name=$2 json; shift 2
  json=$(cd "$bench_root" && cargo build -q --profile "$bench_profile" --message-format=json-render-diagnostics "--$kind" "$name" "$@") || return 1
  jq -r --arg n "$name" 'select(.reason == "compiler-artifact" and .target.name == $n and .executable != null) | .executable' <<<"$json" | tail -n 1
}

# bench_bin NAME [CARGO ARGS...]: the path of a bin, built under the profile.
bench_bin() { bench_built bin "$@"; }

# bench_example NAME: the path of an example, built under the profile.
bench_example() { bench_built example "$@"; }
