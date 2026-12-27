(define (KEPT-RUN-SH) (-> () sym)
  (cat
    (list "store=$1; reads=$2; shift 2\nfor d in $reads; do [ -e \"$d\" ] || exec \"$@\"; done\n" (SH-SHA 256)
      "\nkey=$({ uname -m; { getconf GNU_LIBC_VERSION 2>/dev/null || uname -srm; }; ulimit -a; env | grep -E \
       '^(QUENCH|QX)' | sort; printf '%s\\n' \"$0\"\n  for d in $reads; do find -L \"$d\" -type f ! -name .git -print0 \
       | LC_ALL=C sort -z | xargs -0 $H256; done\n  for a in \"$@\"; do if [ -f \"$a\" ]; then $H256 < \"$a\"; else \
       printf 'word %s\\n' \"$a\"; fi; done; } | $H256 | cut -c1-48)\nt=$(mktemp /tmp/qx.run.XXXXXX) || exec \"$@\"; \
       trap 'rm -f \"$t\"' EXIT\nif { read -r sum && cat > \"$t\"; } 2>/dev/null < \"$store$key\" && [ \"$sum\" = \
       \"$($H256 < \"$t\")\" ]; then touch -c \"$store$key\" 2>/dev/null; cat \"$t\"; exit 0; fi\n\"$@\" > \"$t\"; \
       status=$?; cat \"$t\"; new=$store$key.$$\n[ $status != 0 ] || { mkdir -p \"$store\" && { $H256 < \"$t\" && cat \
       \"$t\"; } > \"$new\" && mv \"$new\" \"$store$key\"; } 2>/dev/null || rm -f \"$new\" 2>/dev/null; exit $status")))
(define (kept-prefix reads) (-> (sym) (seq sym))
  (list "sh" "-c" (KEPT-RUN-SH) (KEPT-RUN-SH) (%symcat (dir-of (qx)) "../qx-kept-runs/") reads))
(define (kept-run at reads run) (-> (sym sym (seq (or sym int))) (seq (or sym int)))
  (%cons at (app (kept-prefix reads) run)))
(define (KEPT-TEST-SH) (-> () sym)
  "d=$(mktemp -d /tmp/qx.kept.XXXXXX); mkdir $d/in; echo 1 > $d/in/x; echo a > $d/file; : > $d/runs\nprintf \
   '#!/bin/sh\\necho r >> %s/runs; cat \"$1\"; ! grep -q bad \"$1\"\\n' $d > $d/tool; chmod +x $d/tool\nk() { \
   said=$(sh -c \"$0\" \"$0\" $d/kept/ $d/in $d/tool $d/file); echo \"$said $? $(grep -c r $d/runs)\"; }\nk; k; echo b \
   > $d/file; k; echo 2 > $d/in/x; k; echo '# new' >> $d/tool; k; echo bad > $d/file; k; k; echo b > $d/file; k\nfor f \
   in $d/kept/*; do : > $f; done; k; k; rm -r $d/kept; : > $d/kept; k; k; rm -r $d")
(define (kept-law) (-> () Law)
  (let ((said (outcome (run-one (list "sh" "-c" (KEPT-TEST-SH) (KEPT-RUN-SH))))))
    (Law (quote kept-runs)
      (if (%eq? said "a 0 1\na 0 1\nb 0 2\nb 0 3\nb 0 4\nbad 1 5\nbad 1 6\nb 0 6\nb 0 7\nb 0 7\nb 0 8\nb 0 9\n")
        #t
        (cat
          (list
            "a stored run answers for something else, a failure was stored, or a store that is cut off or takes no \
             files changes the answer: "
            said))))))
(define (PLACES-TEST-SH) (-> () sym)
  "d=$(mktemp -d /tmp/qx.places.XXXXXX); export QX_PLACES=$d/p; : > $d/log\nprintf '#!/bin/sh\\nns() { v=$(date \
   +%%s%%N 2>/dev/null); case $v in *[!0-9]*|\"\") python3 -c \"import time; print(time.time_ns())\";; *) echo \
   \"$v\";; esac; }\\nn=${2##*/}; echo \"$(ns) $n\" >> %s/log; sleep 0.05; echo \"$(ns) -$n\" >> %s/log; exit $n\\n' \
   $d $d > $d/tool; chmod +x $d/tool\nfor n in 2 1 1 0 2 1 2 0 1 1 2 1; do sh -c \"$0 held \\\"\\$@\\\"\" held $n \
   $d/tool $d/by.img $d/$n; [ $? = $n ] || echo \"status of $n\"; done & for n in 1 2 1 2 1 1; do sh -c \"$0 held \
   \\\"\\$@\\\"\" held $n $d/tool $d/by.img $d/$n & done; wait\nsort -n $d/log | awk '{ n += $2; if (n > 4) over = 1 } \
   END { print NR / 2, n + 0, over + 0 }'; rm -r /tmp/qx.places.\"${d#/tmp/qx.places.}\"")
(define (weights-right?) (-> () bool)
  (let ((is (fn (img size weight) (= (held-weight img size) weight))))
    (all? (fn (right) right)
      (list (is "a/by.img" 1000000 0) (is "a/by.img" 2000000 1) (is "a/by.img" 5000000 1) (is "a/by.img" 6000000 2)
        (is "a/b.img" 6000000 1)))))
(define (at-once-places-law) (-> () Law)
  (let ((said (outcome (run-one (list "sh" "-c" (PLACES-TEST-SH) (HELD-SH))))))
    (Law (quote places-four)
      (if (if (%eq? said "18 0 0\n") (weights-right?) #f)
        #t
        (%symcat "programs run, places in use at the end, more than four at once: " said)))))
(define (at-once-run lang which) (-> (sym int) (seq sym)) (at-once-as (quote qx-at-once-) lang which))
(define (at-once-as name lang which) (-> (sym sym int) (seq sym)) (linked-as (quote at-once) name lang which))
(define (linked-as step name lang which) (-> (sym sym sym int) (seq sym))
  (let* ((job (run-one (language-job step lang)))
         (made
           (if (ran? job) (split-lines (bytes (out-of job))) (die (cat (list "no images to test: " (outcome job))))))
         (runtime (cat (list (dir-of (qx)) name lang which ".img"))))
    (begin
      (%sys-write runtime
        (cat (list (text-or-empty (%sys-read (tested lang))) (text-or-empty (%sys-read (text-at made 0))))))
      (list (starter) runtime (text-at made which)))))
(define (text-at ls i) (-> ((seq (seq int)) int) sym)
  (if (%null? ls) "" (if (= i 0) (text (%car ls)) (text-at (%cdr ls) (- i 1)))))
(define (at-once-job run f far) (-> ((seq sym) sym sym) (seq (or sym int)))
  (kept-run "tests/lua54/testes/" "."
    (app run (list (quote -e) (cat (list "_port = true; _soft = true; local far = '" far "'")) f))))
(define (at-once-laws) (-> () (seq Law))
  (let* ((run (at-once-run (quote lua) 1)) (js (at-once-run (quote js) 1)) (alone (fn (as) (kept-run "./" "" as))))
    (app (list (kept-law) (at-once-places-law))
      (at-once-of (quote at-once-)
        (quote (js-loops js-loop-leaves js-switch-unit js-small-literals lua-known-calls lua-inner-handed
                 js-host-arguments lua-hot-fill js-identity js-typed-asked js-tagged-once))
        (run-all
          (list (alone (app js (list "tests/js-loops.js"))) (alone (app js (list "tests/js-loop-leaves.js")))
            (alone (app js (list "tests/js-switch-unit.js"))) (alone (app js (list "tests/js-small-literals.js")))
            (alone (app run (list "tests/lua-known-calls.lua"))) (alone (app run (list "tests/lua-inner-handed.lua")))
            (alone (app js (list "tests/js-host-arguments.js"))) (alone (app run (list "tests/lua-hot-fill.lua")))
            (alone (app js (list "tests/js-identity.js"))) (alone (app js (list "tests/js-typed-asked.js")))
            (alone (app js (list "tests/js-tagged-once.js")))))))))
(define (tight-laws) (-> () (seq Law))
  (let* ((run (at-once-run (quote lua) 2))
         (was (names-of (ms-rows (AT-ONCE-MS))))
         (cases
           (concat-map
             (fn (f)
               (map
                 (fn (far)
                   (let* ((name (if (%eq? far "") f (cat (list f "-" far))))
                          (cost (int-in (nm-get was name (nm-get was f 0)))))
                     (%cons cost (%cons name (at-once-job run f far)))))
                 (STARTS)))
             (lua-suite)))
         (ordered (sort-keyed cases))
         (names (map (fn (p) (%car (%cdr p))) ordered))
         (rs (run-all (map (fn (p) (%cdr (%cdr p))) ordered))))
    (begin
      (%sys-write (AT-ONCE-MS)
        (%sys-show (map2 (fn (p r) (list (%car (%cdr p)) (max-int (%car p) (ms-of r)))) ordered rs)))
      (at-once-of (quote tight-) names rs))))
(define (STARTS) (-> () (seq sym))
  (list "" "starts-three-words-later" "starts-at-the-next-line-of-the-heap-and-three-words-later-than-that"))
(define (lua-suite) (-> () (seq sym))
  (let ((fs
          (keep (fn (f) (if (ends? (quote .lua) f) (not (%eq? f (quote all.lua))) #f))
            (folder-names "tests/lua54/testes/"))))
    (if (%null? fs) (die "tests/lua54 has no files: is the submodule checked out?") fs)))
(define (AT-ONCE-MS) (-> () sym) (%symcat (dir-of (qx)) (quote qx-at-once.ms)))
(define (ms-rows path) (-> (sym) (seq (pair sym int)))
  (map (fn (r) (%cons (text-or-empty (kid r 0)) (int-in (kid r 1)))) (one-in (text-or-empty (%sys-read path)))))
(define (at-once-of kind fs rs) (-> (sym (seq sym) (seq Ran)) (seq Law))
  (if (if (pair? fs) (pair? rs) #f)
    (%cons (Law (%symcat kind (%car fs)) (if (ran? (%car rs)) #t (outcome (%car rs))))
      (at-once-of kind (%cdr fs) (%cdr rs)))
    (if (and (%null? fs) (%null? rs))
      (quote ())
      (list (Law (%symcat kind (quote count)) "case and result counts differ")))))
