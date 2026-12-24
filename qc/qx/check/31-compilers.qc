(data Subject (Subject (img sym) (maker sym) (js-in sym) (lua-in sym) (spec-ann sym)))
(data Small (Small (grows sym) (power sym) (p1 sym) (ann sym) (reversed sym) (tagged-ann sym) (tagged-p1 sym)))
(define (paren xs) (%symcat "(" (%symcat (cat (map (fn (x) (%symcat (text-or-empty x) " ")) xs)) ")")))
(define (projection-write path t) (-> (sym sym) sym)
  (if (proof-write! path t) path (die (%symcat "cannot write projection file " path))))
(define (written name t) (projection-write (tmp name) t))
(define (text-job img name data) (list (%symcat (dir-of (qx)) (quote quench)) img (written name data)))
(define (ann-input ann) (-> (sym) sym) (paren (list (paren (list "ann" ann "syntax")))))
(define (specialized how ann givens) (paren (list how ann givens)))
(define (spec-job maker name how ann givens)
  (app (text-job maker name (specialized how ann givens)) (list (projection-write (made-file name) ""))))
(define (ownerless out) (-> (sym) sym) (%sys-show (ownerless-in (read-data out))))
(define (ownerless-in t) (-> (data) data)
  (cond ((pair? t) (%cons (ownerless-in (%car t)) (ownerless-in (%cdr t))))
        ((if (sym? t) (starts? "&" t) #f) (let ((n (%find t "%" 0))) (if (digit? (%symbyte t 1)) (%symcat "v" (%slice t n (%byte-len t))) (%symcat "f_" (%slice t (+ 1 n) (%byte-len t))))))
        (else t)))
(define (made-file name) (%symcat (tmp name) (quote .out)))
(define (made name o)
  (if (%eq? o "0")
      (let ((out (text-or-empty (%sys-read (made-file name)))))
        (if (%eq? out "") (die (%symcat "missing projection output " name)) out))
      o))
(define (main-of lined) (%sys-show (kid (read-data lined) 2)))
(define (residual-output? out lined) (-> (sym bool) truth)
  (let* ((forms (%sys-parse out)) (t (kid forms 0)))
    (cond ((not (exact-fields? forms 1)) #f)
          ((head-is? t (quote residual)) (lined-residual? t))
          (lined #f) (else (residual-let? t)))))
(define (same-term what got want)
  (if (residual-output? want #t) (same-or what got want) (%symcat (quote not-a-residual:) (shorten want))))
(define (compiled-by name compiler in) (applied-to compiler (written name (cat (list "(quote " in ")")))))
(define (applied-to compiler in) (list (qx) (quote show) (quote applied) compiler in))
(define (GROWS) (quote (let ((fold (fn (f acc xs) (if (%null? xs) acc (fold f (f (%car xs) acc) (%cdr xs))))) (last-digit (fn (n acc) (%cons (%rem n 10) acc)))) (fold last-digit (quote ()) x))))
(define (residual? got) (if (residual-output? got #f) #t (shorten got)))
(define (JS-PROGRAM) (quote tests/js-forms.js))
(define (tagged-parts) (list (on-prog (TAGGED)) (program-in (tagged-defs (FACT)))))
(define (facts-job file) (list (qx) (quote show) (quote analysis) file))
(define (facts-text o)
  (let ((t (%sys-read (text (line (bytes o)))))) (if (%null? t) (begin (say (list (quote "no facts: ") o)) (%exit 1)) (%sys-text t))))
(define (KEPT-DIR) (-> () sym) "target/qx-projected/")
(define (kept-key j) (-> ((seq (or sym int))) int)
  (if (if (< 2 (len j)) (if (ends? "/quench" (text-or-empty (nth j 0))) (ends? ".img" (text-or-empty (nth j 1))) #f) #f)
      (%hash (cat (list (text-or-empty (nth j 1)) " " (text-or-empty (%sys-read (text-or-empty (nth j 2))))))) 0))
(define (kept-path k ext) (-> (int sym) sym) (cat (list (KEPT-DIR) (itos k) ext)))
(define (kept-out j) (-> ((seq (or sym int))) (or sym nil))
  (let ((k (kept-key j)))
    (if (= k 0) (quote ())
        (let ((o (%sys-read (kept-path k ".out"))))
          (if (%null? o) (quote ())
              (if (< 3 (len j))
                  (let ((m (%sys-read (kept-path k ".made")))) (if (%null? m) (quote ()) (begin (%sys-write (text-or-empty (nth j 3)) m) (%sys-text o))))
                  (%sys-text o)))))))
(define (keep-out! j o) (-> ((seq (or sym int)) sym) sym)
  (let ((k (kept-key j)))
    (if (= k 0) o
        (begin (if (< 3 (len j)) (%sys-write (kept-path k ".made") (text-or-empty (%sys-read (text-or-empty (nth j 3))))) 0)
               (%sys-write (kept-path k ".out") o) o))))
(define (kept-merge olds outs) (-> ((seq (or sym nil)) (seq sym)) (seq sym))
  (if (%null? olds) (quote ())
      (if (%null? (%car olds)) (if (pair? outs) (%cons (%car outs) (kept-merge (%cdr olds) (%cdr outs))) (quote ())) (%cons (%car olds) (kept-merge (%cdr olds) outs)))))
(define (projection-jobs jobs) (-> ((seq (seq (or sym int)))) (seq sym))
  (let* ((olds (map kept-out jobs)) (todo (map (fn (p) (%car p)) (keep (fn (p) (%null? (%cdr p))) (zip jobs olds)))))
    (if (%null? todo) (kept-merge olds (quote ()))
        (begin (run-one (list "mkdir" "-p" (KEPT-DIR))) (kept-merge olds (map (fn (p) (keep-out! (%car p) (%cdr p))) (zip todo (ran-jobs todo))))))))
(define (job-key j) (-> ((seq (or sym int))) int)
  (%hash (cat (map (fn (a) (if (sym? a) (if (if (starts? "/tmp/qx-check-" a) (ends? ".qc" a) #f) (text-or-empty (%sys-read a)) a) (itos a))) j))))
(define (key-out k ks outs) (-> (int (seq int) (seq sym)) sym)
  (if (if (pair? ks) (pair? outs) #f) (if (= k (%car ks)) (%car outs) (key-out k (%cdr ks) (%cdr outs))) ""))
(define (ran-jobs jobs) (-> ((seq (seq (or sym int)))) (seq sym))
  (let* ((ks (map job-key jobs)) (once (one-per-key (zip ks jobs) (quote ()))) (outs (ran-once (map (fn (p) (%cdr p)) once))))
    (map (fn (k) (key-out k (map (fn (p) (%car p)) once) outs)) ks)))
(define (one-per-key ps seen) (-> ((seq (pair int (seq (or sym int)))) (seq (pair int (seq (or sym int))))) (seq (pair int (seq (or sym int)))))
  (if (pair? ps) (one-per-key (%cdr ps) (if (any? (fn (q) (= (%car q) (%car (%car ps)))) seen) seen (app seen (list (%car ps))))) seen))
(define (ran-once jobs) (-> ((seq (seq (or sym int)))) (seq sym))
  (let ((rs (run-all jobs)))
    (if (checked-batch? rs (len jobs)) (map out-of rs)
        (begin (say (list "incomplete or failed projection jobs: " (len rs) " of " (len jobs) " results"))
               (each (fn (r) (if (ran? r) 0 (begin (say (list (outcome r) " " (err-of r))) 0))) rs)
               (%exit 1)))))
(define (JS-IN) (job (quote free) (quote js) (JS-PROGRAM) (quote ())))
(define (LUA-IN) (job (quote free) (quote lua) (quote tests/coroutine-init.lua) (quote ())))
(define (laws-subject)
  (let ((t (projection-jobs (list (mix-image) (JS-IN) (LUA-IN) (facts-job (quote qc/kernel/spec.qc)) (list (qx) (quote show) (quote maker) (quote x.lua))))))
    (Subject (image-of (text-nth t 0)) (image-of (text-nth t 4)) (main-of (text-nth t 1)) (main-of (text-nth t 2)) (facts-text (text-nth t 3)))))
(define (laws-small s)
  (match s
    ((Subject img _ _ _ _)
     (let ((t (projection-jobs (list (text-job img (quote comp-grows) (%sys-show (list (quote mix) (GROWS) (term-rows (GROWS)) (quote ()))))
                              (on-image img (quote off-power) (list (quote mix) (POWER) (term-rows (POWER)) (quote ((n 5)))))
                              (on-image img (quote off-p1) (asked (quote lined) (prog-parts)))
                              (on-image img (quote off-ann) (asked (quote bta) (list (EVAL-ON-PROG) (quote (prog)))))
                              (on-image img (quote off-p1r) (asked (quote reversed) (prog-parts)))
                              (on-image img (quote tagged-ann) (asked (quote bta) (list (on-prog (TAGGED)) (quote (prog)))))
                              (on-image img (quote tagged-p1) (asked (quote lined) (tagged-parts)))))))
       (Small (text-nth t 0) (text-nth t 1) (text-nth t 2) (text-nth t 3) (text-nth t 4) (text-nth t 5) (text-nth t 6))))))
(define (laws-half s m)
  (match s
    ((Subject _ maker js-in lua-in spec-ann)
     (match m
       ((Small _ power p1 ann _ tagged-ann _)
        (projection-jobs (list (spec-job maker (quote off-p2) "spec" spec-ann (ann-input ann))
                               (spec-job maker (quote off-p2r) "reversed" spec-ann (ann-input ann))
                               (spec-job maker (quote comp-p1-lua) "spec" (facts-text (text-nth (projection-jobs (list (facts-job (quote x.lua)))) 0)) lua-in)
                               (spec-job maker (quote comp-p1-js) "spec" (facts-text (text-nth (projection-jobs (list (facts-job (quote x.js)))) 0)) js-in)
                               (run-term (quote off-power-3) (list (quote let) (quote ((x 3))) (one-in power)))
                               (run-term (quote off-p1-5) (list (quote let) (quote ((x 5))) (kid (read-data p1) 1)))
                               (run-term (quote off-p1-10) (list (quote let) (quote ((x 10))) (kid (read-data p1) 1)))
                               (spec-job maker (quote tagged-p2) "spec" spec-ann (ann-input tagged-ann)))))))))
(define (prover-law) (-> () Law) (let ((bad (prover-faults))) (Law (quote prover) (if (%null? bad) #t (shorten (%sys-show bad))))))
(define (compiler-laws)
  (let* ((s (laws-subject)) (m (laws-small s)) (t (laws-half s m)) (p2 (made (quote off-p2) (text-nth t 0)))
         (tagged-p2 (made (quote tagged-p2) (text-nth t 7)))
         (runs (projection-jobs (list (compiled-by (quote off-target) (written (quote off-p2-main) (main-of p2)) (%sys-show (program-in (FACT))))
                                      (compiled-by (quote tagged-target) (written (quote tagged-p2-main) (main-of tagged-p2)) (%sys-show (program-in (tagged-defs (FACT)))))))))
    (match m
      ((Small grows power p1 ann p1-reversed _ tagged-p1)
       (list (Law (quote mix-power) (power-verdict (one-in power) (text-nth t 4)))
             (Law (quote mix-p1) (p1-verdict (kid (read-data p1) 1) (text-nth t 5) (text-nth t 6)))
             (Law (quote mix-p2) (same-term (quote target:) (text-nth runs 0) (cat (list p1 (nl)))))
             (Law (quote mix-p2-size) (size-verdict p2 (match s ((Subject _ _ _ _ spec-ann) (+ (%byte-len ann) (%byte-len spec-ann))))))
             (Law (quote mix-order) (same-or (quote reversed:) (%symcat p1-reversed (made (quote off-p2r) (text-nth t 1))) (%symcat p1 p2)))
             (Law (quote mix-ends) (residual? grows))
             (Law (quote lua-p1) (residual? (made (quote comp-p1-lua) (text-nth t 2))))
             (Law (quote js-p1) (residual? (made (quote comp-p1-js) (text-nth t 3))))
             (Law (quote tagged-p1) (residual? tagged-p1))
             (Law (quote tagged-jones) (same-term (quote untagged:) (ownerless tagged-p1) (ownerless p1)))
             (Law (quote tagged-p2) (same-term (quote target:) (text-nth runs 1) (cat (list tagged-p1 (nl))))))))))
(define (projection-laws)
  (let* ((s (laws-subject)) (made-by (fn (l) (text (line (bytes (text-nth (projection-jobs (list (list (qx) (quote show) (quote compiler) l))) 0)))))) (lua (made-by "x.lua")))
    (match s
      ((Subject _ maker _ lua-in _)
       (let ((t (projection-jobs (list (compiled-by (quote comp-lua) lua lua-in)
                                       (spec-job maker (quote comp-p1-lua) "spec" (facts-text (text-nth (projection-jobs (list (facts-job (quote x.lua)))) 0)) lua-in)))))
         (list (Law (quote lua-p2) (same-term (quote target:) (text-nth t 0) (cat (list (made (quote comp-p1-lua) (text-nth t 1)) (nl)))))))))))
(define (PRINTED) (quote (
  tests/js-push-pop.js
  tests/js-float32-bits.js
  tests/js-own-data.js
  tests/js-array-walks.js
  tests/js-switch-many.js
  tests/js-array-holes.js
  tests/lua-class-each.lua tests/lua-text-order.lua
  tests/lua-dict-miss.lua tests/lua-empty-fields.lua tests/lua-call-results.lua
  tests/js-dict-miss.js
  tests/lua-mixed-numbers.lua
  tests/lua-nil-fields.lua
  tests/lua-given-objects.lua
  tests/js-count-edges.js
  tests/js-forms.js
  tests/js-fixed-calls.js
  tests/js-function-properties.js
  tests/js-global-declarations.js
  tests/js-initial-globals.js
  tests/js-same-values.js
  tests/js-loose-equality.js
  tests/js-callee-replacement.js
  tests/js-error-message.js
  tests/js-property-read.js
  tests/js-getter-classes.js
  tests/js-regexp-steps.js
  tests/js-regexp-many-ways.js
  tests/js-map-keys.js
  tests/js-text-add.js
  tests/js-typed-elements.js
  tests/js-array-append.js
  tests/js-loop-facts.js
  tests/lua-loop-facts.lua
  tests/js-bounded-sum.js
  tests/lua-callable-meta.lua
  tests/lua-field-missing.lua
  tests/lua-method-class.lua
  tests/lua-while-order.lua
  tests/coroutine-init.lua
  tests/lua-loop-update.lua
  tests/js-numbers.js
  tests/js-operator-kinds.js
  tests/js-number-calls.js
  tests/js-far-index.js
  tests/js-halfway-digits.js
  tests/lua-loop-strips.lua
  target/awfy/list.lua
  )))
(define (printed-laws)
  (let* ((n (len (PRINTED))) (rs (run-all (app (map (fn (f) (list (qx) (quote show) (quote value) f)) (PRINTED)) (map (fn (f) (list (qx) (quote show) (quote p1-value) f)) (PRINTED))))))
    (app (native-laws)
      (map (fn (p) (Law (cat (list (quote printed) (sp) (%car p))) (same-print (%car (%cdr p)) (%cdr (%cdr p)))))
           (zip (PRINTED) (zip (take rs n) (drop rs n)))))))
(define (same-print interpreted compiled) (-> (Ran Ran) (or bool sym))
  (cond ((not (ran? interpreted)) (%symcat "interpreter failed: " (shorten (outcome interpreted))))
        ((not (ran? compiled)) (%symcat "P1 failed: " (shorten (outcome compiled))))
        (else (let ((want (outcome interpreted)) (got (outcome compiled)))
                (if (%eq? want got) #t (cat (list "interpreted: " (shorten want) ", compiled: " (shorten got))))))))
(data Native (Native (name sym) (file sym) (want sym)))
(define (NATIVES) (-> () (seq Native))
  (list (Native "printed-loops" "qc/qx/check/prof/loops.qc" "(191995840 (10113753404750 7 3) (2 1) (1.9999999999999991 50))")
        (Native "printed-box-over-kept" "qc/kernel/heap-tests/12-box-over-kept.qc" "2699992")))
(define (native-laws) (-> () (seq Law)) (map (fn (p) (native-law (%car p) (%cdr p))) (zip (NATIVES) (run-all (map native-run (NATIVES))))))
(define (native-run n) (-> (Native) (seq sym)) (match n ((Native _ f _) (list "sh" "-c" (cat (list (dir-of (qx)) "quench $(" (qx) " show native " f ")"))))))
(define (native-law n r) (-> (Native Ran) Law) (match n ((Native name _ want) (Law name (if (%eq? (outcome r) want) #t (shorten (outcome r)))))))
