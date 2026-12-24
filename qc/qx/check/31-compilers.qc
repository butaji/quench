(data Subject (Subject (img sym) (maker sym) (spec sym) (js-in sym) (lua-in sym) (spec-ann sym)))
(data Small (Small (cogen sym) (lua-ann sym) (grows sym) (power sym) (p1 sym) (ann sym) (reversed sym) (tagged-ann sym) (tagged-p1 sym)))
(data Half (Half (cogen-img sym) (js-ann sym) (p2 sym) (p2-reversed sym) (lua-comp sym) (lua-p1 sym) (tagged-comp sym) (powers (seq sym))))
(data Made (Made (js-comp sym) (js-p1 sym) (self sym) (lua sym) (js sym) (small sym) (lua-run sym) (target sym) (tagged sym) (tagged-run sym)))
(define (paren xs) (%symcat "(" (%symcat (cat (map (fn (x) (%symcat (text-or-empty x) " ")) xs)) ")")))
(define (projection-write path t) (-> (sym sym) sym)
  (if (proof-write! path t) path (die (%symcat "cannot write projection file " path))))
(define (written name t) (projection-write (tmp name) t))
(define (text-job img name data) (list (%symcat (dir-of (qx)) (quote quench)) img (written name data)))
(define (ann-input ann) (paren (list (paren (list "ann" ann)))))
(define (specialized how ann givens) (paren (list how ann givens)))
(define (spec-job maker name how ann givens)
  (app (text-job maker name (specialized how ann givens)) (list (projection-write (made-file name) ""))))
(define (made-file name) (%symcat (tmp name) (quote .out)))
(define (made name o)
  (if (%eq? o "0")
      (let ((out (text-or-empty (%sys-read (made-file name)))))
        (if (%eq? out "") (die (%symcat "missing projection output " name)) out))
      o))
(define (main-of lined) (%sys-show (kid (read-data lined) 1)))
(define (residual-rows? rows lines) (-> (data bool) truth)
  (cond ((%null? rows) #t) ((not (pair? rows)) #f)
        ((not (exact-fields? (%car rows) 2)) #f)
        ((not (sym? (kid (%car rows) 0))) #f)
        ((if lines (not (int? (kid (%car rows) 1))) #f) #f)
        (else (residual-rows? (%cdr rows) lines))))
(define (residual-let? t) (-> (data) truth)
  (if (exact-fields? t 3) (if (%eq? (kid t 0) (quote let)) (residual-rows? (kid t 1) #f) #f) #f))
(define (residual-output? out lined) (-> (sym bool) truth)
  (let* ((forms (%sys-parse out)) (t (kid forms 0)))
    (cond ((not (exact-fields? forms 1)) #f)
          ((not (exact-fields? t 3)) #f)
          ((%eq? (kid t 0) (quote residual))
           (if (residual-let? (kid t 1)) (residual-rows? (kid t 2) #t) #f))
          (lined #f) (else (residual-let? t)))))
(define (same-term what got want)
  (if (residual-output? want #t) (same-or what got want) (%symcat (quote not-a-residual:) (shorten want))))
(define (compiled-by name compiler in) (job (quote run) (quote qc) (written name (cat (list "(begin (heap-budget! " (HEAP-ROOM) ") (let ((svals (quote " in "))) " (main-of compiler) "))"))) (quote ())))
(define (GROWS) (quote (let ((fold (fn (f acc xs) (if (%null? xs) acc (fold f (f (%car xs) acc) (%cdr xs))))) (last-digit (fn (n acc) (%cons (%rem n 10) acc)))) (fold last-digit (quote ()) x))))
(define (residual? got) (if (residual-output? got #f) #t (shorten got)))
(define (JS-PROGRAM) (quote tests/js-forms.js))
(define (TAGGED-ON-PROG) (list (quote let) (list (list (quote run) (TAGGED))) (quote ((run prog) x))))
(define (tagged-parts) (list (TAGGED-ON-PROG) (program-in (tagged-defs (FACT)))))
(define (facts-job file) (list (qx) (quote show) (quote analysis) file))
(define (facts-text o)
  (let ((t (%sys-read (text (line (bytes o)))))) (if (%null? t) (begin (say (list (quote "no facts: ") o)) (%exit 1)) (%sys-text t))))
(define (KEPT-DIR) (-> () sym) "target/qx-projected/")
(define (kept-key j) (-> ((seq (or sym int))) int)
  (if (if (< 2 (len j)) (if (ends? "/quench" (arg-at j 0)) (ends? ".img" (arg-at j 1)) #f) #f)
      (%hash (cat (list (arg-at j 1) " " (text-or-empty (%sys-read (arg-at j 2)))))) 0))
(define (arg-at j i) (-> ((seq (or sym int)) int) sym) (let ((x (nth j i))) (if (sym? x) x "")))
(define (kept-path k ext) (-> (int sym) sym) (cat (list (KEPT-DIR) (itos k) ext)))
(define (kept-out j) (-> ((seq (or sym int))) (or sym nil))
  (let ((k (kept-key j)))
    (if (= k 0) (quote ())
        (let ((o (%sys-read (kept-path k ".out"))))
          (if (%null? o) (quote ())
              (if (< 3 (len j))
                  (let ((m (%sys-read (kept-path k ".made")))) (if (%null? m) (quote ()) (begin (%sys-write (arg-at j 3) m) (%sys-text o))))
                  (%sys-text o)))))))
(define (keep-out! j o) (-> ((seq (or sym int)) sym) sym)
  (let ((k (kept-key j)))
    (if (= k 0) o
        (begin (if (< 3 (len j)) (%sys-write (kept-path k ".made") (text-or-empty (%sys-read (arg-at j 3)))) 0)
               (%sys-write (kept-path k ".out") o) o))))
(define (kept-merge olds outs) (-> ((seq (or sym nil)) (seq sym)) (seq sym))
  (if (%null? olds) (quote ())
      (if (%null? (%car olds)) (if (pair? outs) (%cons (%car outs) (kept-merge (%cdr olds) (%cdr outs))) (quote ())) (%cons (%car olds) (kept-merge (%cdr olds) outs)))))
(define (language-facts o) (%sys-show (kid (read-data (facts-text o)) 0)))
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
(define (laws-subject)
  (let ((t (projection-jobs (list (mix-image)
                           (job (quote qc) (quote qc) (offline-file (quote comp-spec) (FILES (quote specializer)) (%sys-show (quote (spec-lined ann svals)))) (quote ()))
                           (job (quote free) (quote js) (JS-PROGRAM) (quote ()))
                           (job (quote free) (quote lua) (quote tests/coroutine-init.lua) (quote ()))
                           (facts-job (quote qc/kernel/spec.qc))
                           (list (qx) (quote show) (quote maker) (quote x.lua))))))
    (Subject (image-of (text-nth t 0)) (image-of (text-nth t 5)) (text-nth t 1) (main-of (text-nth t 2)) (main-of (text-nth t 3)) (facts-text (text-nth t 4)))))
(define (laws-small s)
  (match s
    ((Subject img maker _ _ _ spec-ann)
     (let ((t (projection-jobs (list (spec-job maker (quote comp-cogen-text) "spec" spec-ann (ann-input spec-ann))
                              (facts-job (quote x.lua))
                              (text-job img (quote comp-grows) (%sys-show (list (quote mix) (GROWS) (quote ()))))
                              (on-image img (quote off-power) (list (quote mix) (POWER) (quote ((n 5)))))
                              (on-image img (quote off-p1) (%cons (quote lined) (prog-parts)))
                              (on-image img (quote off-ann) (list (quote bta) (EVAL-ON-PROG) (quote (prog))))
                              (on-image img (quote off-p1r) (%cons (quote reversed) (prog-parts)))
                              (on-image img (quote tagged-ann) (list (quote bta) (TAGGED-ON-PROG) (quote (prog))))
                              (on-image img (quote tagged-p1) (%cons (quote lined) (tagged-parts)))))))
       (Small (made (quote comp-cogen-text) (text-nth t 0)) (language-facts (text-nth t 1)) (text-nth t 2) (text-nth t 3) (text-nth t 4) (text-nth t 5) (text-nth t 6) (text-nth t 7) (text-nth t 8))))))
(define (laws-half s m)
  (match s
    ((Subject _ maker _ _ lua-in spec-ann)
     (match m
       ((Small cogen lua-ann _ power p1 ann _ tagged-ann _)
        (let ((t (projection-jobs (list (native-term (quote comp-cogen) (compiler-main (kid (read-data cogen) 1)))
                                 (facts-job (quote x.js))
                                 (spec-job maker (quote off-p2) "spec" spec-ann (ann-input ann))
                                 (spec-job maker (quote off-p2r) "reversed" spec-ann (ann-input ann))
                                 (spec-job maker (quote comp-p2-lua) "spec" spec-ann (ann-input lua-ann))
                                 (spec-job maker (quote comp-p1-lua) "spec" lua-ann lua-in)
                                 (spec-job maker (quote tagged-p2) "spec" spec-ann (ann-input tagged-ann))
                                 (run-term (quote off-power-3) (list (quote let) (quote ((x 3))) (one-in power)))
                                 (run-term (quote off-p1-5) (list (quote let) (quote ((x 5))) (kid (read-data p1) 1)))
                                 (run-term (quote off-p1-10) (list (quote let) (quote ((x 10))) (kid (read-data p1) 1)))))))
          (Half (image-of (text-nth t 0)) (language-facts (text-nth t 1)) (made (quote off-p2) (text-nth t 2)) (made (quote off-p2r) (text-nth t 3)) (made (quote comp-p2-lua) (text-nth t 4)) (made (quote comp-p1-lua) (text-nth t 5)) (made (quote tagged-p2) (text-nth t 6)) (drop t 7))))))))
(define (laws-made s m h)
  (match s
    ((Subject _ maker _ js-in lua-in spec-ann)
     (match m
       ((Small _ lua-ann _ _ _ ann _ tagged-ann _)
        (match h
          ((Half cogen js-ann p2 _ lua-comp _ tagged-comp _)
           (let ((t (projection-jobs (list (spec-job maker (quote comp-p2-js) "spec" spec-ann (ann-input js-ann))
                                    (spec-job maker (quote comp-p1-js) "spec" js-ann js-in)
                                    (text-job cogen (quote comp-made-self) (ann-input spec-ann))
                                    (text-job cogen (quote comp-made-lua) (ann-input lua-ann))
                                    (text-job cogen (quote comp-made-js) (ann-input js-ann))
                                    (text-job cogen (quote off-made) (ann-input ann))
                                    (compiled-by (quote comp-lua) lua-comp lua-in)
                                    (compiled-by (quote off-target) p2 (%sys-show (program-in (FACT))))
                                    (text-job cogen (quote tagged-made) (ann-input tagged-ann))
                                    (compiled-by (quote tagged-target) tagged-comp (%sys-show (program-in (tagged-defs (FACT)))))))))
             (Made (made (quote comp-p2-js) (text-nth t 0)) (made (quote comp-p1-js) (text-nth t 1)) (text-nth t 2) (text-nth t 3) (text-nth t 4) (text-nth t 5) (text-nth t 6) (text-nth t 7) (text-nth t 8) (text-nth t 9))))))))))
(define (compiler-laws)
  (let* ((s (laws-subject)) (m (laws-small s)) (h (laws-half s m)) (d (laws-made s m h)))
    (match s
      ((Subject _ _ _ js-in lua-in _)
       (match h
         ((Half cogen _ _ _ _ _ _ _)
          (match d
            ((Made js-comp js-p1 _ lua-made js-made small-made _ _ _ _)
             (let* ((rs (projection-jobs (list (compiled-by (quote comp-js) js-comp js-in)
                                        (compiled-by (quote comp-js-self) js-made js-in)
                                        (compiled-by (quote comp-lua-self) lua-made lua-in)
                                        (compiled-by (quote off-target-self) small-made (%sys-show (program-in (FACT)))))))
                    (laws (compiler-verdicts s m h d (text-nth rs 0))))
               (begin (drop-images (list cogen)) (app laws (generated-target-laws m h js-p1 rs))))))))))))
(define (generated-target-laws m h js-p1 rs)
  (match m ((Small _ _ _ _ p1 _ _ _ _)
    (match h ((Half _ _ _ _ _ lua-p1 _ _)
      (list (Law (quote js-p3-target) (same-term (quote target:) (text-nth rs 1) js-p1))
            (Law (quote lua-p3-target) (same-term (quote target:) (text-nth rs 2) lua-p1))
            (Law (quote mix-p3-target) (same-term (quote target:) (text-nth rs 3) p1))))))))
(define (compiler-verdicts s m h d js-run)
  (match s
    ((Subject _ _ spec _ _ spec-ann)
     (match m
       ((Small cogen _ grows power p1 _ p1-reversed _ tagged-p1)
        (match h
          ((Half _ _ p2 p2-reversed lua-comp lua-p1 tagged-comp powers)
           (match d
             ((Made js-comp js-p1 self-made lua-made js-made small-made lua-run target tagged-made tagged-run)
              (list (Law (quote mix-power) (power-verdict (one-in power) (text-nth powers 0)))
                    (Law (quote mix-p1) (p1-verdict (kid (read-data p1) 1) (text-nth powers 1) (text-nth powers 2)))
                    (Law (quote mix-p2) (same-term (quote target:) target p1))
                    (Law (quote mix-p3) (same-term (quote compiler:) small-made p2))
                    (Law (quote mix-p2-size) (size-verdict p2 (* 5 (%byte-len spec))))
                    (Law (quote mix-p3-size) (size-verdict cogen (+ (%byte-len p2) (%byte-len spec-ann))))
                    (Law (quote mix-order) (same-or (quote reversed:) (%symcat p1-reversed p2-reversed) (%symcat p1 p2)))
                    (Law (quote mix-ends) (residual? grows))
                    (Law (quote js-p1) (residual? js-p1))
                    (Law (quote lua-p1) (residual? lua-p1))
                    (Law (quote js-p2) (same-term (quote target:) js-run js-p1))
                    (Law (quote lua-p2) (same-term (quote target:) lua-run lua-p1))
                    (Law (quote cogen-p3) (same-term (quote cogen:) self-made cogen))
                    (Law (quote lua-p3) (same-term (quote compiler:) lua-made lua-comp))
                    (Law (quote js-p3) (same-term (quote compiler:) js-made js-comp))
                    (Law (quote tagged-p1) (residual? tagged-p1))
                    (Law (quote tagged-jones) (same-term (quote untagged:) tagged-p1 p1))
                    (Law (quote tagged-p2) (same-term (quote target:) tagged-run tagged-p1))
                    (Law (quote tagged-p3) (same-term (quote compiler:) tagged-made tagged-comp))))))))))))
(define (PRINTED) (quote (
  tests/js-push-pop.js
  tests/js-float32-bits.js
  tests/js-own-data.js
  tests/js-array-walks.js
  tests/js-switch-many.js
  tests/js-array-holes.js
  tests/lua-class-each.lua
  tests/lua-dict-miss.lua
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
    (%cons (loops-law (ran-nth (run-all (list (LOOPS-JOB))) 0))
      (map (fn (p) (Law (cat (list (quote printed) (sp) (%car p))) (same-print (%car (%cdr p)) (%cdr (%cdr p)))))
           (zip (PRINTED) (zip (take rs n) (drop rs n)))))))
(define (same-print interpreted compiled) (-> (Ran Ran) (or bool sym))
  (cond ((not (ran? interpreted)) (%symcat "interpreter failed: " (shorten (outcome interpreted))))
        ((not (ran? compiled)) (%symcat "P1 failed: " (shorten (outcome compiled))))
        (else (let ((want (outcome interpreted)) (got (outcome compiled)))
                (if (%eq? want got) #t (cat (list "interpreted: " (shorten want) ", compiled: " (shorten got))))))))
(define (LOOPS-JOB) (list "sh" "-c" (cat (list (dir-of (qx)) "quench $(" (qx) " show native qc/qx/check/prof/loops.qc)"))))
(define (loops-law r) (-> (Ran) Law)
  (Law (quote printed-loops) (if (has-text? "(191995840 (10113753404750 7 3) (2 1) (1.9999999999999991 50))" (outcome r)) #t (shorten (outcome r)))))
