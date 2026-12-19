# Sourced by the bench scripts (not run): where cargo puts their binaries, and the one build they share.
#   Profile: QX_PROFILE, default release-thin (no LTO: a one-line Rust edit rebuilds in ~2 s). The
#     fat-LTO `release` profile takes 80-100 s per edit; set QX_PROFILE=release only for official numbers.
#   Target directory: CARGO_TARGET_DIR when set, else cargo's own (cargo metadata).
#   Triple: CARGO_BUILD_TARGET when set, else the [build] target of .cargo/config.toml.
#   Binaries: <target directory>/<triple>/<profile>/<name> (examples/<name> for an example).
bench_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
bench_profile=${QX_PROFILE:-release-thin}
bench_triple=${CARGO_BUILD_TARGET:-$(sed -n 's/^target = "\(.*\)"/\1/p' "$bench_root/.cargo/config.toml" | head -n 1)}
bench_target=${CARGO_TARGET_DIR:-$(cd "$bench_root" && cargo metadata --no-deps --format-version 1 | jq -r .target_directory)}

# bench_build ARGS...: builds the given bin or example under the profile (incremental; quiet on success).
bench_build() { (cd "$bench_root" && cargo build -q --profile "$bench_profile" "$@"); }

# bench_bin NAME: the path of a bin built under the profile.
bench_bin() { echo "$bench_target/$bench_triple/$bench_profile/$1"; }

# bench_example NAME: the path of an example built under the profile.
bench_example() { echo "$bench_target/$bench_triple/$bench_profile/examples/$1"; }
