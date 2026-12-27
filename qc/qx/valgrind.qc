(define (find-valgrind) (-> () sym)
  "vg=$(command -v valgrind) || { echo 'valgrind not found in PATH' >&2; exit 127; }\ncase $vg in /*) ;; *) \
   vg=$PWD/$vg;; esac\n")
(define (clean-profile-env) (-> () sym) "env -i PATH=/usr/bin:/bin ${VALGRIND_LIB+\"VALGRIND_LIB=$VALGRIND_LIB\"} ")
(define (HELD-SH) (-> () sym)
  "held() { w=$1; shift; d=${QX_PLACES:-/tmp/qx-places}; [ \"$w\" -gt 0 ] && mkdir -p \"$d\" && [ -w \"$d\" ] || exec \
   \"$@\"\nif command -v flock >/dev/null 2>&1; then h=0; exec 7> \"$d/line\"; flock 7; while :; do for i in 1 2 3 4; \
   do if [ \"$h\" = 0 ]; then exec 8> \"$d/$i\"; flock -n 8 && h=1; else exec 9> \"$d/$i\"; flock -n 9 && h=2; fi; [ \
   \"$h\" = \"$w\" ] && exec 7>&- && exec \"$@\"; done; sleep 0.05; done; fi\nwhile ! mkdir \"$d/line.lk\" \
   2>/dev/null; do sleep 0.02; done\nh=0; s1=\"\"; s2=\"\"; while :; do for i in 1 2 3 4; do if [ -d \"$d/$i.lk\" ]; \
   then p=$(cat \"$d/$i.lk/pid\" 2>/dev/null || true); [ -n \"$p\" ] && ! kill -0 \"$p\" 2>/dev/null && rm -rf \
   \"$d/$i.lk\"; fi; if mkdir \"$d/$i.lk\" 2>/dev/null; then echo $$ > \"$d/$i.lk/pid\"; if [ \"$h\" = 0 ]; then \
   s1=\"$d/$i.lk\"; h=1; else s2=\"$d/$i.lk\"; h=2; fi; fi; [ \"$h\" = \"$w\" ] && { rmdir \"$d/line.lk\" 2>/dev/null \
   || true; trap '[ -z \"$s1\" ] || rm -rf \"$s1\"; [ -z \"$s2\" ] || rm -rf \"$s2\"' EXIT INT TERM; \"$@\"; exit $?; \
   }; done; sleep 0.05; done; }\n")
(define (held-weight img size) (-> (sym int) int)
  (cond ((< size 1000001) 0) ((if (< 5000000 size) (ends? "/by.img" img) #f) 2) (else 1)))
(define (placed-run argv) (-> ((seq sym)) (seq sym))
  (let ((w (held-weight (text-in argv 1) (file-length (text-in argv 2)))))
    (if (= w 0) argv (app (list "sh" "-c" (%symcat (HELD-SH) "held \"$@\"") "held" (itos w)) argv))))
