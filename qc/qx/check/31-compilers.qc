(data Subject
  (Subject (img sym) (maker sym) (spec sym) (js-in sym) (lua-in sym) (spec-ann sym) (lua-ann sym) (js-ann sym)))
(data Small (Small (grows sym) (power sym) (p1 sym) (ann sym) (reversed sym) (lua-p1 sym) (js-p1 sym) (cogen sym)))
(data Large (Large (cogen-img sym) (lua-part sym) (self-part sym) (p2 sym) (p2-reversed sym) (powers (seq sym))))
(data Half (Half (lua-run sym) (js-run sym)))
(data Made (Made (lua-comp sym) (js-comp sym) (js-part sym) (self sym) (lua sym) (js sym) (small sym) (target sym)))
(define (paren xs) (%symcat "(" (%symcat (cat (map (fn (x) (%symcat (text-or-empty x) " ")) xs)) ")")))
(define (projection-write path t) (-> (sym sym) sym)
  (if (wrote? path t) path (die (%symcat "cannot write projection file " path))))
(define (written name t) (projection-write (tmp name) t))
(define (scratch-job path script) (-> (sym sym) (seq sym))
  (list "sh" "-c" (%symcat "trap 'rm -f \"$0\" \"$0.made\"' EXIT; " script) path))
(define (projection-job img name data run) (-> (sym sym sym sym) (seq sym))
  (let ((f (written name data)))
    (app (scratch-job f "\"$@\"")
      (app (kept-prefix "")
        (list "sh" "-c" (%symcat (HELD-SH) run) "projection" (itos (held-weight img (file-length f))) (starter) img
          f)))))
(define (text-job img name data) (projection-job img name data "held \"$@\""))
(define (maker-job maker name asked)
  (projection-job maker name asked
    "r=$(held \"$@\" \"$4.made\") || exit $?; if [ \"$r\" = 0 ]; then test -s \"$4.made\" && cat \"$4.made\"; else \
     printf '%s' \"$r\"; fi"))
(define (ann-input ann) (paren (list (paren (list "ann" ann)))))
(define (apart-input ann) (-> (sym) sym) (paren (list (paren (list "ann" ann)) "apart")))
(define (specialized how ann givens) (paren (list how ann givens)))
(define (spec-job maker name how ann givens) (maker-job maker name (specialized how ann givens)))
(define (part-job maker name spec-ann ann) (spec-job maker name "apart" spec-ann (paren (list ann))))
(define (main-of lined) (%sys-show (kid (read-data lined) 1)))
(define (residual-output? out lined) (-> (sym bool) truth)
  (let* ((forms (%sys-parse out)) (t (kid forms 0)))
    (cond
      ((not (exact-fields? forms 1)) #f)
      ((head-is? t (quote residual)) (lined-residual? t))
      (lined #f)
      (else (residual-let? t)))))
(define (same-term what got want)
  (if (residual-output? want #t) (same-or what got want) (%symcat (quote not-a-residual:) (shorten want))))
(define (compiled-by name compiler in) (run-by name (main-of compiler) in))
(define (run-by name compiler in)
  (job (quote run) (quote qc)
    (offline-file name (FILES (quote specializer))
      (cat
        (list "(begin (heap-budget! " (itos (HEAP-ROOM)) ") (let ((clean-up finish) (svals (quote " in "))) " compiler
          "))")))
    (quote ())))
(define (cogen-job cogen) (-> (sym) (seq (or sym int)))
  (list (qx) (quote show) (quote asked-compiler) (written (quote comp-cogen) cogen)))
(define (same-part got want)
  (if (residual-output? want #f) (same-or (quote compiler:) got want) (%symcat (quote not-a-residual:) (shorten want))))
(define (GROWS)
  (quote (let
           ((fold (fn (f acc xs) (if (%null? xs) acc (fold f (f (%car xs) acc) (%cdr xs)))))
            (last-digit (fn (n acc) (%cons (%rem n 10) acc))))
           (fold last-digit (quote ()) x))))
(define (residual? got) (if (residual-output? got #f) #t (shorten got)))
(define (JS-PROGRAM) (quote tests/js-forms.js))
(define (facts-job file) (list (qx) (quote show) (quote typed-facts) file))
(define (compiler-step-jobs step) (-> (sym) (seq (seq sym))) (map (fn (l) (language-job step l)) (list "lua" "js")))
(define (next-step cs step) (begin (finish-projection 2 cs) (start-projection (compiler-step-jobs step))))
(define (made-compiler-job lang) (language-job (quote made-compiler) lang))
(define (facts-text o)
  (let ((t (%sys-read (text (to-newline (bytes o))))))
    (if (%null? t) (begin (say (list (quote "no facts: ") o)) (%exit 1)) (%sys-text t))))
(define (checked-batch? rs n) (-> ((seq Ran) int) bool) (if (< 0 n) (if (= (len rs) n) (all? ran? rs) #f) #f))
(define (batch-outs n rs) (-> (int (seq Ran)) (seq sym))
  (if (checked-batch? rs n)
    (map out-of rs)
    (begin
      (say (list "incomplete or failed projection jobs: " (len rs) " of " n " results"))
      (each (fn (r) (if (ran? r) 0 (begin (say (list (outcome r) " " (err-of r))) 0))) rs)
      (%exit 1))))
(define (projection-jobs jobs) (-> ((seq (seq (or sym int)))) (seq sym)) (batch-outs (len jobs) (run-all jobs)))
(define (start-projection jobs) (-> ((seq (seq (or sym int)))) (pair (pair int int) (seq Going))) (spawn-start jobs))
(define (finish-projection n h) (-> (int (pair (pair int int) (seq Going))) (seq sym)) (batch-outs n (await-jobs h)))
(define (laws-subject)
  (let ((t
          (projection-jobs
            (list (mix-image)
              (job (quote qc) (quote qc)
                (offline-file (quote comp-spec) (FILES (quote specializer))
                  (%sys-show (quote (fn (clean-up) (spec-lined clean-up ann svals)))))
                (quote ()))
              (job (quote free) (quote js) (JS-PROGRAM) (quote ()))
              (job (quote free) (quote lua) (quote tests/coroutine-init.lua) (quote ()))
              (facts-job (quote qc/kernel/spec.qc)) (list (qx) (quote show) (quote maker) (quote x.lua))
              (facts-job (quote x.lua)) (facts-job (quote x.js))))))
    (Subject (image-of (text-nth t 0)) (image-of (text-nth t 5)) (text-nth t 1) (main-of (text-nth t 2))
      (main-of (text-nth t 3)) (facts-text (text-nth t 4)) (facts-text (text-nth t 6)) (facts-text (text-nth t 7)))))
(define (laws-small s)
  (match s
    ((Subject img maker _ js-in lua-in spec-ann lua-ann js-ann)
     (let ((t
             (projection-jobs
               (list (spec-job maker (quote comp-p1-js) "spec-whole" js-ann js-in)
                 (spec-job maker (quote comp-p1-lua) "spec-whole" lua-ann lua-in)
                 (text-job img (quote comp-grows) (%sys-show (list (quote mix) (GROWS) (quote ()))))
                 (on-image img (quote off-power) (list (quote mix) (POWER) (quote ((n 5)))))
                 (on-image img (quote off-p1) (%cons (quote lined) (prog-parts)))
                 (on-image img (quote off-ann) (list (quote bta) (EVAL-ON-PROG) (quote (prog))))
                 (on-image img (quote off-p1r) (%cons (quote reversed) (prog-parts)))
                 (spec-job maker (quote comp-cogen-text) "spec" spec-ann (ann-input spec-ann))))))
       (Small (text-nth t 2) (text-nth t 3) (text-nth t 4) (text-nth t 5) (text-nth t 6) (text-nth t 1) (text-nth t 0)
         (text-nth t 7))))))
(define (laws-large s m)
  (match s
    ((Subject _ maker _ _ _ spec-ann lua-ann _)
     (match m
       ((Small _ power p1 ann _ _ _ cogen)
        (let ((t
                (projection-jobs
                  (list (cogen-job cogen) (spec-job maker (quote off-p2) "spec" spec-ann (ann-input ann))
                    (spec-job maker (quote off-p2r) "reversed" spec-ann (ann-input ann))
                    (part-job maker (quote comp-part-lua) spec-ann lua-ann)
                    (part-job maker (quote comp-part-self) spec-ann spec-ann)
                    (run-term (quote off-power-3) (list (quote let) (quote ((x 3))) (one-in power)))
                    (run-term (quote off-p1-5) (list (quote let) (quote ((x 5))) (kid (read-data p1) 1)))
                    (run-term (quote off-p1-10) (list (quote let) (quote ((x 10))) (kid (read-data p1) 1)))))))
          (Large (image-of (text-nth t 0)) (text-nth t 3) (text-nth t 4) (text-nth t 1) (text-nth t 2) (drop t 5))))))))
(define (laws-made s m l cs)
  (match s
    ((Subject _ maker _ _ _ spec-ann lua-ann js-ann)
     (match m
       ((Small _ _ _ ann _ _ _ _)
        (match l
          ((Large cogen _ _ p2 _ _)
           (let* ((mixing (next-step cs (quote made-compiler)))
                  (t
                    (projection-jobs
                      (list (part-job maker (quote comp-part-js) spec-ann js-ann)
                        (maker-job cogen (quote comp-made-js) (apart-input js-ann))
                        (maker-job cogen (quote comp-made-lua) (apart-input lua-ann))
                        (maker-job cogen (quote comp-made-self) (apart-input spec-ann))
                        (maker-job cogen (quote off-made) (ann-input ann))
                        (compiled-by (quote off-target) p2 (%sys-show (program-in (FACT)))))))
                  (c (finish-projection 2 (next-step mixing (quote compiler-image)))))
             (Made (image-of (text-nth c 0)) (image-of (text-nth c 1)) (text-nth t 0) (text-nth t 3) (text-nth t 2)
               (text-nth t 1) (text-nth t 4) (text-nth t 5))))))))))
(define (laws-half s d)
  (match s
    ((Subject _ _ _ js-in lua-in _ _ _)
     (match d
       ((Made lua-comp js-comp _ _ _ _ _ _)
        (let ((t
                (projection-jobs
                  (list (maker-job lua-comp (quote comp-lua) lua-in) (maker-job js-comp (quote comp-js) js-in)))))
          (Half (main-of (text-nth t 0)) (main-of (text-nth t 1)))))))))
(define (target-of name made comp in ran) (-> (sym sym sym sym sym) sym)
  (if (%eq? made comp) ran (text-nth (projection-jobs (list (compiled-by name made in))) 0)))
(define (compiler-laws)
  (begin
    (say
      (list
        "    js-p3, lua-p3 and cogen-p3 compare before the clean-up; the rounds of push.sh run them with it: qx check \
         cleaned-laws"))
    (compiler-laws-in)))
(define (compiler-laws-in)
  (let* ((s (laws-subject))
         (cs (start-projection (compiler-step-jobs (quote begun-compiler))))
         (m (laws-small s))
         (l (laws-large s m))
         (d (laws-made s m l cs))
         (h (laws-half s d)))
    (match s
      ((Subject _ _ _ js-in lua-in _ _ _)
       (match l
         ((Large cogen lua-part _ p2 _ _)
          (match h
            ((Half lua-run js-run)
             (match d
               ((Made _ _ js-part _ lua-made js-made small-made target)
                (let* ((rs
                         (list (target-of (quote comp-js-self) js-made js-part js-in js-run)
                           (target-of (quote comp-lua-self) lua-made lua-part lua-in lua-run)
                           (target-of (quote off-target-self) small-made p2 (%sys-show (program-in (FACT))) target)))
                       (laws (compiler-verdicts s m l h d)))
                  (begin (drop-images (list cogen)) (app laws (generated-target-laws m rs))))))))))))))
(define (begun-input ann) (-> (sym) sym) (paren (list (paren (list "ann" ann "syntax")) "begun")))
(define (same-begun got file) (-> (sym sym) (or bool sym))
  (let* ((from "(residual (quote (half () ")
         (end " ())")
         (want (facts-text file))
         (rest (%slice got (%byte-len from) (- (%byte-len got) (%byte-len end)))))
    (if (if (starts? from got) (ends? end got) #f)
      (if (if (starts? "(quote (half " want) (ends? rest want) #f) #t (same-or (quote compiler:) rest want))
      (%symcat (quote not-half-a-residual:) (shorten got)))))
(define (cleaned-laws)
  (match (laws-subject)
    ((Subject _ maker _ _ _ spec-ann lua-ann js-ann)
     (let* ((begun (start-projection (rev (compiler-step-jobs (quote begun-compiler)))))
            (t (projection-jobs (list (spec-job maker (quote comp-cogen-text) "spec" spec-ann (ann-input spec-ann)))))
            (cogen (text-nth t 0))
            (img (image-of (text-nth (projection-jobs (list (cogen-job cogen))) 0)))
            (g
              (projection-jobs
                (list (maker-job img (quote comp-begun-js) (begun-input js-ann))
                  (maker-job img (quote comp-begun-lua) (begun-input lua-ann))
                  (maker-job img (quote comp-cleaned-self) (ann-input spec-ann)))))
            (want (finish-projection 2 begun)))
       (begin
         (drop-images (list img))
         (list (Law (quote js-p3-cleaned) (same-begun (text-nth g 0) (text-nth want 0)))
           (Law (quote lua-p3-cleaned) (same-begun (text-nth g 1) (text-nth want 1)))
           (Law (quote cogen-p3-cleaned) (same-term (quote cogen:) (text-nth g 2) cogen))))))))
(define (generated-target-laws m rs)
  (match m
    ((Small _ _ p1 _ _ lua-p1 js-p1 _)
     (list (Law (quote js-p3-target) (same-term (quote target:) (text-nth rs 0) js-p1))
       (Law (quote lua-p3-target) (same-term (quote target:) (text-nth rs 1) lua-p1))
       (Law (quote mix-p3-target) (same-term (quote target:) (text-nth rs 2) p1))))))
(define (compiler-verdicts s m l h d)
  (match s
    ((Subject _ _ spec _ _ spec-ann _ _)
     (match m
       ((Small grows power p1 _ p1-reversed lua-p1 js-p1 cogen)
        (match l
          ((Large _ lua-part self-part p2 p2-reversed powers)
           (match h
             ((Half lua-run js-run)
              (match d
                ((Made _ _ js-part self-made lua-made js-made small-made target)
                 (list (Law (quote mix-power) (power-verdict (one-in power) (text-nth powers 0)))
                   (Law (quote mix-p1) (p1-verdict (kid (read-data p1) 1) (text-nth powers 1) (text-nth powers 2)))
                   (Law (quote mix-p2) (same-term (quote target:) target p1))
                   (Law (quote mix-p3) (same-term (quote compiler:) small-made p2))
                   (Law (quote mix-p2-size) (size-verdict (%sys-show (kid (read-data p2) 1)) (* 5 (%byte-len spec))))
                   (Law (quote mix-p3-size) (size-verdict cogen (* 5 (%byte-len spec-ann))))
                   (Law (quote mix-order) (same-or (quote reversed:) (%symcat p1-reversed p2-reversed) (%symcat p1 p2)))
                   (Law (quote mix-ends) (residual? grows)) (Law (quote js-p1) (residual? js-p1))
                   (Law (quote lua-p1) (residual? lua-p1)) (Law (quote js-p2) (same-term (quote target:) js-run js-p1))
                   (Law (quote lua-p2) (same-term (quote target:) lua-run lua-p1))
                   (Law (quote cogen-p3) (same-part self-made self-part))
                   (Law (quote lua-p3) (same-part lua-made lua-part))
                   (Law (quote js-p3) (same-part js-made js-part))))))))))))))
(define (PRINTED)
  (quote (tests/js-typed-loops.js tests/js-whole-doubles.js tests/lua-whole-doubles.lua tests/lua-shared-out.lua
           tests/js-typed-views.js tests/js-first-push.js tests/js-length-above.js tests/js-regexp-answers.js
           tests/js-text-rest.js tests/js-int32-far.js tests/js-locale-compare.js tests/js-regexp-guards.js
           tests/js-switch-places.js tests/js-collate-prefix.js tests/js-pausing-loops.js tests/js-private-sites.js
           tests/js-class-call-names.js tests/js-regexp-failed-tries.js tests/js-regexp-runs.js
           tests/js-regexp-wide-sets.js tests/js-protocol-places.js tests/js-literal-layouts.js
           tests/js-array-species.js tests/js-json-shapes.js tests/js-json-parse-shapes.js tests/js-typed-writes.js
           tests/js-many-layouts.js tests/js-sparse-copies.js tests/js-same-kinds.js tests/js-loop-shared.js
           tests/js-loop-kinds.js tests/js-loop-joins.js tests/js-index-of.js tests/js-float-words.js
           tests/js-array-fills.js tests/lua-known-unfolded.lua tests/lua-loop-if-assign.lua
           tests/lua-object-after-if.lua tests/lua-class-captured.lua tests/lua-class-changes.lua
           tests/js-later-params.js tests/js-float-bits.js tests/js-global-vars.js tests/js-powers.js
           tests/js-key-walks.js tests/js-array-blocks.js tests/js-match-result.js tests/js-letters.js
           tests/js-known-callees.js tests/js-global-sites.js tests/js-array-runs.js tests/js-watched-prototypes.js
           tests/js-known-math.js tests/js-math-getter.js tests/js-namespace-calls.js tests/js-typed-length.js
           tests/js-private-places.js tests/js-wide-objects.js tests/js-push-pop.js tests/js-array-moves.js
           tests/js-symbol-members.js tests/js-typed-moves.js tests/js-setter-sites.js tests/js-float32-bits.js
           tests/js-own-data.js tests/js-array-walks.js tests/js-switch-many.js tests/js-array-holes.js
           tests/lua-class-each.lua tests/lua-dict-miss.lua tests/js-dict-miss.js tests/lua-mixed-numbers.lua
           tests/lua-nil-fields.lua tests/lua-given-objects.lua tests/lua-filled.lua tests/js-count-edges.js
           tests/js-forms.js tests/js-fixed-calls.js tests/js-function-properties.js tests/js-global-declarations.js
           tests/js-global-lookup.js tests/js-initial-globals.js tests/js-same-values.js tests/js-loose-equality.js
           tests/js-callee-replacement.js tests/js-error-message.js tests/js-property-read.js tests/js-getter-classes.js
           tests/js-regexp-steps.js tests/js-regexp-many-ways.js tests/js-map-keys.js tests/js-text-add.js
           tests/js-typed-elements.js tests/js-array-append.js tests/js-loop-facts.js tests/lua-loop-facts.lua
           tests/js-bounded-sum.js tests/js-raw-sums.js tests/js-equal-literals.js tests/js-counting.js
           tests/js-counting-eval.js tests/js-null-in-array.js tests/lua-callable-meta.lua tests/lua-field-missing.lua
           tests/lua-method-class.lua tests/lua-while-order.lua tests/coroutine-init.lua tests/lua-loop-update.lua
           tests/js-numbers.js tests/js-progressions.js tests/js-operator-kinds.js tests/js-number-calls.js
           tests/js-far-index.js tests/js-halfway-digits.js tests/lua-loop-strips.lua target/awfy/list.lua
           tests/js-bits-and-branches.js tests/js-typed-bits.js tests/js-print-flags.js tests/lua-print-flags.lua)))
(define (interpreted-prints) (-> () (seq (seq sym)))
  (let ((js (tested-run (quote js))) (lua (tested-run (quote lua))))
    (map (fn (f) (app (if (ends? (quote .lua) f) lua js) (list "--no-jit" f))) (PRINTED))))
(define (printed-laws)
  (let* ((n (len (PRINTED)))
         (rs (run-all (app (interpreted-prints) (map (fn (f) (list (qx) (quote show) (quote p1-value) f)) (PRINTED))))))
    (app (native-laws)
      (map (fn (p) (Law (cat (list (quote printed) (sp) (%car p))) (same-print (%car (%cdr p)) (%cdr (%cdr p)))))
        (zip (PRINTED) (zip (take rs n) (drop rs n)))))))
(define (same-print interpreted compiled) (-> (Ran Ran) (or (lits 1) sym))
  (cond
    ((not (ran? interpreted)) (%symcat "interpreter failed: " (shorten (outcome interpreted))))
    ((not (ran? compiled)) (%symcat "P1 failed: " (shorten (outcome compiled))))
    (else
      (let ((want (outcome interpreted)) (got (outcome compiled)))
        (if (%eq? want got) 1 (cat (list "interpreted: " (shorten want) ", compiled: " (shorten got))))))))
(define (program-job file) (list "sh" "-c" (cat (list (starter) " $(" (qx) " show native " file ")"))))
(define (native-laws)
  (let ((rs (run-all (list (program-job "qc/qx/check/prof/loops.qc") (program-job "qc/qx/check/prof/many-values.qc")))))
    (list
      (gives-law (quote printed-loops) "(191995840 (10113753404750 7 3) (2 1) (1.9999999999999991 50))" (ran-nth rs 0))
      (gives-law (quote printed-many-values) "(1375 . 2790)" (ran-nth rs 1)))))
(define (gives-law name want r) (-> (sym str Ran) Law)
  (Law name (if (has-text? want (outcome r)) #t (shorten (outcome r)))))
(define (HELPER-PROGRAMS)
  (quote ((fn (z) (let ((g (fn (n) (%mul n 99999999999)))) (%cons (g (%len z)) (g 7))))
          (fn (z)
            (let ((f (fn (a n) (if (%lt 0 n) (%cons (f a (%sub n 1)) 1) (let ((x (%cons n n))) (%cons a x))))))
              (%cons (%mul (%len z) 77777777777777) (f (%cons 1 z) 9))))
          (fn (z)
            (let ((f (fn (a n) (if (%lt 0 n) (f (%cons n a) (%sub n 1)) a))))
              (%cons (%mul (%len z) 77777777777777) (f z 9))))
          (fn (z)
            (let ((f (fn (a n) (if (%lt 0 n) (%cons (f a (%sub n 1)) a) (%cons (%fadd 0.5 (%car a)) a)))))
              (%cons (%mul (%len z) 77777777777777) (f (%cons 1.5 z) 9)))))))
(define (LINKED-PROGRAMS)
  (map
    (fn (w)
      (list (quote world) w
        (quote (fn (z%is16) (let ((f (fn (b%is16 i%int) (%store b%is16 i%int 1)))) (f (%alloc 3) (%len z%is16)))))))
    (quote (((one const 1 one)) (proven (one const 1 one))))))
(define (tests-index? unit) (-> (sym) bool) (bool (<= 0 (%find unit "kq.fault4" 0))))
(define (image-parts-law name world open linked)
  (let* ((path (tree-tmp (%symcat name (process-number))))
         (input (%symcat path ".in"))
         (files (list input path (%symcat path ".map") (%symcat path ".links") (%symcat path ".parts")))
         (_ (each remove-file files))
         (body (quote (let ((id (fn (v%%1) v%%1))) (fn (v%%2) (id v%%2)))))
         (facts
           (quote ((v%%1 open 255 -2305843009213693952 2305843009213693952)
                   (v%%2 open 255 -2305843009213693952 2305843009213693952))))
         (term (if linked (list (quote %typed) (list (quote quote) facts) body) body))
         (_ (projection-write input (%sys-show (list world 10 (quote ()) term))))
         (r (run-one (list (starter) (%symcat (dir-of (starter)) "by.img") input path)))
         (present (map (fn (f) (not (%eq? "" (text-or-empty (%sys-read f))))) (%cdr files))))
    (begin
      (each remove-file files)
      (Law name
        (if (and (ran? r) (%eq? (out-of r) "0") (%eq? (%sys-show present) (%sys-show (list #t #t open linked))))
          #t
          (cat (list "image, map, links and parts: " (%sys-show present) " " (shorten (outcome r)))))))))
(define (effect-slots-law img)
  (let* ((term (quote (let ((b (%alloc 2)) (a (%store b 0 19)) (c (%store b 1 23))) (%load b 1))))
         (r (run-one (on-image img "effect-slots" term)))
         (s (outcome r))
         (write "(store (trusted cells)")
         (first (%find s write 0)))
    (Law (quote effects-without-global-slots)
      (if (and (ran? r) (<= 0 first) (<= 0 (%find s write (+ first 1))) (not (has-text? "(%sym g:_" s)))
        #t
        (shorten s)))))
(define (inline-branches-law img)
  (let* ((term
           (quote (let
                    ((big (fn (x) (if (%lt x 1) x (%add 1 (big (%sub x 1))))))
                     (left (fn (x) (if (%lt x 5) x (big (%add 1 x)))))
                     (right (fn (x) (if (%lt x 5) (big (%add 1 x)) x)))
                     (small (fn (x) (if (%lt x 5) (%add 1 x) (%sub x 1)))))
                    (fn (a b) (%add (small (left a)) (right b))))))
         (r (run-one (on-image img "inline-branches" term)))
         (s (outcome r)))
    (Law (quote inline-branches)
      (if (and (ran? r) (has-text? "(func left " s) (has-text? "(func right " s) (not (has-text? "(func small " s)))
        #t
        (shorten s)))))
(define (helper-laws)
  (let* ((img (image-of (text-nth (run-jobs (list (native-job (quote printer)))) 0)))
         (print-all
           (fn (ps)
             (run-all (map (fn (p) (on-image img (%symcat (quote helpers-) (itos (%hash (%sys-show p)))) p)) ps))))
         (rs (print-all (HELPER-PROGRAMS)))
         (hashes
           (print-all
             (quote ((fn (x) (%hash (%add x 1)))
                     (fn (x) (%hash (%said-int x)))
                     (fn (x) (if (%eq? (%kind x) (quote int)) (%hash x) 0))
                     (fn (x) (%hash x))))))
         (linked (map (fn (r) (if (ran? r) (tests-index? (out-of r)) (outcome r))) (print-all (LINKED-PROGRAMS))))
         (matches? (fn (seen want) (same-lists? (fn (x y) (%eq? x y)) seen want))))
    (list (inline-branches-law img) (effect-slots-law img) (image-parts-law (quote closed-image) (quote ()) #f #f)
      (image-parts-law (quote open-image) (quote typed) #t #t)
      (image-parts-law (quote linked-image) (quote ((proven (one const 1 one)) 1347821568 2148683776 1 ())) #f #t)
      (Law (quote hash-input-kinds)
        (let ((seen
                (map
                  (fn (r)
                    (if (and (ran? r) (has-text? "imul" (out-of r))) (has-text? "kq.hash" (out-of r)) (outcome r)))
                  hashes)))
          (if (matches? seen (list #f #f #f #t)) #t (shorten (%sys-show seen)))))
      (Law (quote linked-index)
        (if (matches? linked (list #t #f))
          #t
          (cat (list "a linked program and a proven one test an index: " (%sys-show linked)))))
      (Law (quote printed-helpers)
        (if (all? ran? rs)
          (helpers-same (concat-map (fn (r) (helpers-in (one-in (out-of r)))) rs) (quote ()))
          (%symcat "the printer failed: " (shorten (%sys-show (map outcome rs)))))))))
(define (ROOTED-UNITS) (quote ("x.js" "x.lua" "x.wasm")))
(define (ROOTED-PLAIN) (quote ("mix" "agree" "printer" "checker" "driver" "check" "aot" "prof")))
(define (root-verdict name rs)
  (Law (%symcat (quote roots-) name)
    (if (all? (fn (r) (if (ran? r) (all-kept? (split-lines (bytes (out-of r)))) #f)) rs)
      #t
      (shorten (cat (map outcome rs))))))
(define (show-qx step f) (list (qx) (quote show) step f))
(define (root-laws)
  (let* ((ks (KIND-ROWS))
         (us (ROOTED-UNITS))
         (ps (ROOTED-PLAIN))
         (w1
           (run-all
             (app (list1 (native-job (quote rooted)))
               (app (map (fn (p) (show-qx (quote kinds) (%cdr p))) ks)
                 (app (map (fn (f) (show-qx (quote image) f)) us)
                   (app (map (fn (f) (show-qx (quote unit-table) f)) us)
                     (list (show-qx (quote unit-specializer) (quote x.js))
                       (show-qx (quote unit-printer) (quote x.js)))))))))
         (w2
           (let ((img (image-of (outcome (ran-nth w1 0)))))
             (run-all
               (app (map (fn (f) (show-qx (quote roots-main) f)) us)
                 (app (map (fn (f) (show-qx (quote roots-units) f)) us)
                   (app (map (fn (f) (show-qx (quote roots) f)) ps)
                     (app (map (fn (h) (on-image img (%symcat (quote roots-) h) (harmed h))) (HARMS))
                       (list1 (on-image img (quote roots-one-way) (ONE-WAY)))))))))))
    (root-law-results ks us ps w1 w2)))
(define (root-law-results ks us ps w1 w2)
  (let* ((nk (len ks))
         (nu (len us))
         (np (len ps))
         (told (take (drop w1 1) nk))
         (main-rs (take w2 nu))
         (unit-rs (take (drop w2 nu) nu))
         (plain-rs (take (drop w2 (+ nu nu)) np))
         (harm-rs (drop w2 (+ nu (+ nu np)))))
    (app
      (map
        (fn (p)
          (Law (%car (%car p)) (shrink-verdict (%car (%car p)) (if (ran? (%cdr p)) (share-told (out-of (%cdr p))) -1))))
        (zip ks told))
      (app (map (fn (p) (root-verdict (%car p) (list (%car (%cdr p)) (%cdr (%cdr p))))) (zip us (zip main-rs unit-rs)))
        (app (map (fn (p) (root-verdict (%car p) (list1 (%cdr p)))) (zip ps plain-rs))
          (app
            (map (fn (p) (Law (%symcat (quote roots-refuse-) (%car p)) (refused-as? (%car p) (outcome (%cdr p)))))
              (zip (HARMS) harm-rs))
            (list1
              (Law (quote roots-number-of-one-way)
                (refused-as? (quote none) (outcome (ran-nth harm-rs (len (HARMS)))))))))))))
(define (share-told t) (-> (sym) int)
  (let ((told (one-in t))) (/ (* 1000 (int-in (kid told 1))) (int-in (kid told 2)))))
(define (KIND-ROWS) (-> () (seq (pair sym sym)))
  (quote ((run-kinds-js . "x.js") (run-kinds-lua . "x.lua") (run-kinds-wasm . "x.wasm"))))
(define (all-kept? ls) (-> ((seq (seq int))) bool)
  (let ((said (keep pair? ls))) (if (pair? said) (all? (fn (l) (%eq? (text l) "()")) said) #f)))
(define (HARMS) (quote (none forgotten hushed unmapped unsaved resized beyond silent kindless nameless)))
(define (harmed how)
  (list (quote harmed) how (quote f)
    (quote (let
             ((f
                (fn (a b n)
                  (if (%lt 0 n) (let ((x (f a b (%sub n 1)))) (%cons (%cons x a) (%cons (%store b 1 x) n)))
                    (%cons n n)))))
             (f (%cons 1 2) (%alloc 3) 9)))))
(define (ONE-WAY) (-> () Term)
  (quote (world typed
           (fn (n%int%1)
             (let
               ((f
                  (fn (p%float%1 p%int%2)
                    (let ((r%int%7 (if (%lt p%int%2 -1022) -1022 p%int%2)))
                      (let ((r%int%3 (%add r%int%7 1023)))
                        (let ((r%int%4 (%shl r%int%3 52)))
                          (let ((r%float%5 (%bitsf r%int%4))) (%fmul p%float%1 r%float%5))))))))
               (f 3.0 n%int%1))))))
(define (refused-as? how said) (-> (sym sym) (or bool sym))
  (if
    (case how
      ((none) (%eq? said "()"))
      ((forgotten) (has-text? "(unnoted f " said))
      ((hushed unmapped) (has-text? "(lost f " said))
      ((unsaved) (has-text? "(unset f " said))
      ((kindless) (has-text? "(refused (no-kind machine-code f " said))
      ((nameless) (has-text? "(refused (no-kind printer " said))
      ((resized) (has-text? "(top f " said))
      ((beyond) (has-text? "(under f " said))
      (else (has-text? "(loud f " said)))
    #t
    (shorten said)))
(define (helper-name f) (kid f 1))
(define (helpers-in unit)
  (keep
    (fn (f)
      (let ((name (%sys-text (helper-name f)))) (if (%eq? (%find name "kq." 0) 0) (not (starts? "kq.main" name)) #f)))
    (all-kids unit)))
(define (helpers-same fs seen) (-> ((seq Term) (seq Term)) (or bool sym))
  (if (%null? fs)
    (if (< (len seen) 5) (cat (list "only " (itos (len seen)) " helpers were printed")) #t)
    (let ((was (keep (fn (s) (%eq? (helper-name s) (helper-name (%car fs)))) seen)))
      (cond
        ((%null? was) (helpers-same (%cdr fs) (%cons (%car fs) seen)))
        ((%eq? (%sys-show (%car was)) (%sys-show (%car fs))) (helpers-same (%cdr fs) seen))
        (else
          (cat
            (list (%sys-text (helper-name (%car fs))) " depends on what was printed before it: "
              (shorten (%sys-show (%car was))) " and " (shorten (%sys-show (%car fs))))))))))
