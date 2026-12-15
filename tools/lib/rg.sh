# Sourced by the lint gates: sets rg_bin to a working ripgrep, or exits saying what needs it.
# Usage: . "$root_dir/tools/lib/rg.sh"; rg_require "Rust linting"
rg_require() {
    rg_bin="$(command -v rg || true)"
    for candidate in /opt/homebrew/bin/rg /usr/local/bin/rg /usr/bin/rg; do
        if [[ -x "$candidate" ]] && "$candidate" --version >/dev/null 2>&1; then
            rg_bin="$candidate"
            break
        fi
    done
    if [[ -z "$rg_bin" ]]; then
        printf 'ripgrep is required for %s\n' "$1" >&2
        exit 1
    fi
}
