(define (find-valgrind) (-> () sym)
  "vg=$(command -v valgrind) || { echo 'valgrind not found in PATH' >&2; exit 127; }\ncase $vg in /*) ;; *) \
   vg=$PWD/$vg;; esac\n")
(define (clean-profile-env) (-> () sym) "env -i PATH=/usr/bin:/bin ${VALGRIND_LIB+\"VALGRIND_LIB=$VALGRIND_LIB\"} ")
