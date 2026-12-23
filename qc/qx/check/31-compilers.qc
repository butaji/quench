(data CompParts (CompParts (img sym) (spec sym) (lua sym) (js sym)))
(data CompAnns (CompAnns (self sym) (lua sym) (js sym) (grows sym)))
(data CompGen (CompGen (cogen sym) (lua-in sym) (js-in sym) (lua-comp sym) (js-comp sym) (lua-p1 sym) (js-p1 sym)))
(data CompMade (CompMade (js-run sym) (lua-run sym) (self-made sym) (lua-made sym) (js-made sym)))
(define (paren xs) (%symcat "(" (%symcat (cat (map (fn (x) (%symcat (text-or-empty x) " ")) xs)) ")")))
(define (written name t) (let ((f (tmp name))) (begin (%sys-write f t) f)))
(define (text-job img name data) (list (%symcat (dir-of (qx)) (quote quench)) img (written name data)))
(define (js-applied out) (kid (kid (kid (kid (read-data out) 0) 2) 0) 2))
(define (applied app names) (%sys-show (%cons (kid app 0) names)))
(define (interpreter app names) (paren (list "bta-extern" (applied app names) (%sys-show names))))
(define (ann-input ann) (paren (list (paren (list "ann" ann)))))
(define (compiler-of spec ann) (paren (list "mix" spec (ann-input ann))))
(define (same-term what got want) (if (%eq? (%slice want 0 5) "(let ") (same-or what got want) (%symcat (quote not-a-residual:) (shorten want))))
(define (compiled-by name compiler in) (job (quote run) (quote qc) (written name (cat (list "(begin (heap-budget! " (HEAP-ROOM) ") (let ((svals (quote " in "))) " compiler "))"))) (quote ())))
(define (GROWS) (quote (let ((fold (fn (f acc xs) (if (%null? xs) acc (fold f (f (%car xs) acc) (%cdr xs))))) (last-digit (fn (n acc) (%cons (%rem n 10) acc)))) (fold last-digit (quote ()) x))))
(define (input names app) (%sys-show (map (fn (p) (list (%car p) (kid (%cdr p) 1))) (zip names (kids-from app 1)))))
(define (residual? got) (if (%eq? (%slice got 0 5) "(let ") #t (shorten got)))
(define (JS-PROGRAM) (quote tests/js-forms.js))
(define (comp-first)
  (let ((t1 (run-jobs (list (mix-image)
                            (job (quote qc) (quote qc) (offline-file (quote comp-spec) (FILES (quote specializer)) (%sys-show (quote (spec ann svals)))) (quote ()))
                            (job (quote free) (quote lua) (quote tests/coroutine-init.lua) (quote ()))
                            (job (quote qc) (quote js) (JS-PROGRAM) (quote ()))))))
    (CompParts (image-of (text-nth t1 0)) (text-nth t1 1) (text-nth t1 2) (text-nth t1 3))))
(define (comp-anns b)
  (match b
    ((CompParts img spec lua-src js-src)
     (let* ((lua (read-data lua-src)) (js (js-applied js-src)) (t2 (run-jobs (list (text-job img (quote comp-self) (paren (list "self" spec (tmp (quote comp-ann-spec)))))
                               (text-job img (quote comp-ann-lua) (interpreter lua (quote (lua-tree))))
                               (text-job img (quote comp-ann-js) (interpreter js (quote (js-tree js-path))))
                               (text-job img (quote comp-grows) (%sys-show (list (quote mix) (GROWS) (quote ()))))))))
       (CompAnns (text-nth t2 0) (text-nth t2 1) (text-nth t2 2) (text-nth t2 3))))))
(define (comp-gen b a)
  (match b
    ((CompParts img spec lua-src js-src)
     (match a
       ((CompAnns self lua-ann js-ann _)
        (let* ((lua (read-data lua-src)) (js (js-applied js-src)) (lua-in (input (quote (lua-tree)) lua)) (js-in (input (quote (js-tree js-path)) js))
               (t3 (run-jobs (list (native-job (written (quote comp-cogen) (cat (list "(let ((svals " (%sys-show (IN)) ")) (begin (%sys-out 1 (%sys-show " self ")) (%exit 0)))"))))
                                   (text-job img (quote comp-p2-lua) (compiler-of spec lua-ann))
                                   (text-job img (quote comp-p2-js) (compiler-of spec js-ann))
                                   (text-job img (quote comp-p1-lua) (paren (list "mix-extern" (applied lua (quote (lua-tree))) lua-in)))
                                   (text-job img (quote comp-p1-js) (paren (list "mix-extern" (applied js (quote (js-tree js-path))) js-in)))))))
          (CompGen (image-of (text-nth t3 0)) lua-in js-in (text-nth t3 1) (text-nth t3 2) (text-nth t3 3) (text-nth t3 4))))))))
(define (comp-made a g)
  (match a
    ((CompAnns _ lua-ann js-ann _)
     (match g
       ((CompGen cogen lua-in js-in lua-comp js-comp _ _)
        (let ((t4 (run-jobs (app (list (compiled-by (quote comp-js) js-comp js-in) (compiled-by (quote comp-lua) lua-comp lua-in))
                                 (list (text-job cogen (quote comp-made-self) (ann-input (%sys-read (tmp (quote comp-ann-spec)))))
                                       (text-job cogen (quote comp-made-lua) (ann-input lua-ann))
                                       (text-job cogen (quote comp-made-js) (ann-input js-ann)))))))
          (CompMade (text-nth t4 0) (text-nth t4 1) (text-nth t4 2) (text-nth t4 3) (text-nth t4 4))))))))
(define (drop-cogen g) (match g ((CompGen cogen _ _ _ _ _ _) (drop-images (list cogen)))))
(define (compiler-verdicts a g m)
  (match a
    ((CompAnns self _ _ grows)
     (match g
       ((CompGen _ _ _ lua-comp js-comp lua-p1 js-p1)
        (match m
          ((CompMade js-run lua-run self-made lua-made js-made)
           (list (Law (quote mix-ends) (residual? grows))
                 (Law (quote js-p1) (residual? js-p1))
                 (Law (quote lua-p1) (residual? lua-p1))
                 (Law (quote js-p2) (same-term (quote target:) js-run js-p1))
                 (Law (quote lua-p2) (same-term (quote target:) lua-run lua-p1))
                 (Law (quote cogen-p3) (same-term (quote cogen:) self-made self))
                 (Law (quote lua-p3) (same-term (quote compiler:) lua-made lua-comp))
                 (Law (quote js-p3) (same-term (quote compiler:) js-made js-comp))))))))))
(define (compiler-laws)
  (let* ((b (comp-first)) (a (comp-anns b)) (g (comp-gen b a)) (m (comp-made a g)))
    (begin (drop-cogen g) (compiler-verdicts a g m))))
(define (PRINTED) (quote (
  tests/js-forms.js
  tests/js-fixed-calls.js
  tests/js-function-properties.js
  tests/js-global-declarations.js
  tests/js-initial-globals.js
  tests/js-same-values.js
  tests/js-null-in-array.js
  tests/js-loose-equality.js
  tests/js-callee-replacement.js
  tests/js-error-message.js
  tests/js-property-read.js
  tests/js-bounded-sum.js
  tests/lua-callable-meta.lua
  tests/lua-field-missing.lua
  tests/lua-method-class.lua
  tests/lua-while-order.lua
  tests/coroutine-init.lua
  tests/lua-loop-update.lua
  target/awfy/list.lua
  tests/js-raw-sums.js
  tests/js-counting.js
  tests/js-counting-eval.js)))
(define (printed-laws)
  (let* ((n (len (PRINTED))) (rs (run-all (app (map (fn (f) (list (qx) (quote show) (quote value) f)) (PRINTED)) (map (fn (f) (list (qx) (quote show) (quote p1-value) f)) (PRINTED))))))
    (map (fn (p) (Law (cat (list (quote printed) (sp) (%car p))) (same-print (%car (%cdr p)) (%cdr (%cdr p)))))
         (zip (PRINTED) (zip (take rs n) (drop rs n))))))
(define (same-print interpreted compiled) (-> (Ran Ran) (or bool sym))
  (cond ((not (ran? interpreted)) (%symcat "interpreter failed: " (shorten (outcome interpreted))))
        ((not (ran? compiled)) (%symcat "P1 failed: " (shorten (outcome compiled))))
        (else (let ((want (outcome interpreted)) (got (outcome compiled)))
                (if (%eq? want got) #t (cat (list "interpreted: " (shorten want) ", compiled: " (shorten got))))))))
