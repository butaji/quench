# Sourced by the shell gates: `clean_env` unsets the variables that lib/board.py's CLEAN_ENV strips, read from there,
# so a shell run and a Python run start from the same environment. Usage: LIB=... ; . "$LIB/clean-env.sh"; clean_env
clean_env() {
  for name in $(PYTHONPATH="$LIB" python3 -B -c 'import board; print(" ".join(board.CLEAN_ENV_UNSET))'); do
    unset "$name"
  done
}
