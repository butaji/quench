(define (mix-call in)
  (let ((a (kid in 1)) (b (kid in 2)))
    (if (pair? a) (mix-by (%sys-text (kid in 0)) a b) (%cons (quote refused) (quote "a program was expected")))))
(define (term-read d)
  (cond
    ((sym? d) d)
    ((%eq? (%kind d) (quote int)) d)
    ((%eq? (%kind d) (quote float)) d)
    ((%null? d) d)
    ((not (pair? d)) (fail (quote not-a-term)))
    ((%eq? (%car d) (quote quote)) (constant (kid d 1)))
    ((%eq? (%car d) (quote let)) (whole-let (rev (map bind-read (all-kids (kid d 1)))) (term-read (kid d 2))))
    ((%eq? (%car d) (quote fn)) (lambda-of (syms-in (kid d 1)) (term-read (kid d 2))))
    ((%eq? (%car d) (quote if)) (test-of (term-read (kid d 1)) (term-read (kid d 2)) (term-read (kid d 3))))
    ((%eq? (%car d) (quote shift)) (shift-of (name-in-term (kid d 1)) (term-read (kid d 2))))
    (else (applied (term-read (%car d)) (map term-read (all-kids (%cdr d)))))))
(define (bind-read d) (list (name-in-term (kid d 0)) (term-read (kid d 1))))
(define (mix-by how a b) (-> (sym (pair Term Term) Term) Term)
  (case how
    ((mix) (mix a (call-givens b)))
    ((mix-extern) (mix-extern a (call-givens b)))
    ((copies-rows) (copies-rows a (rows-given b)))
    ((lined) (let ((rows (call-givens b))) (spec-lined finish (bta a (heads rows)) rows)))
    ((reversed) (let ((rows (call-givens b))) (spec-reversed (bta a (heads rows)) rows)))
    ((watched) (mix-watched a (call-givens b)))
    ((extern-watched) (mix-extern-watched a (call-givens b)))
    ((bta) (bta a (texts-in b)))
    ((bta-extern) (bta-extern a (texts-in b)))
    ((whole-in-file)
     (%sys-write (name-in-term (kid b 0))
       (mixed-text (whole-mixed a (texts-in (all-kids (kid b 1))) (rows-given (kid b 2))))))
    ((whole) (match (whole-mixed a (texts-in b) (quote ())) ((Mixed _ t _) t)))
    ((why) (let ((rows (call-givens b))) (list (mix a rows) (mix-why a rows))))
    ((agree-ranged) (map (fn (p) (if (ag-ranged? (Sides (kid p 1) (kid p 2))) 1 0)) (all-kids a)))
    ((agree-local) (map (fn (p) (if (ag-local-pair? (Sides (kid p 1) (kid p 2))) 1 0)) (all-kids a)))
    ((agree-carry) (map (fn (p) (if (ag-carried? (Sides (kid p 1) (kid p 2))) 1 0)) (all-kids a)))
    ((agree-parts)
     (map (fn (p) (if (parts-agree? (spec-context 0 agreed (quote ())) (Sides (kid p 1) (kid p 2))) 1 0)) (all-kids a)))
    ((agree)
     (map (fn (p) (agreed (spec-context 0 agreed (quote ())) (term-read (kid p 1)) (term-read (kid p 2))))
       (all-kids a)))
    (else (%cons (quote refused) (quote "no such call of mix")))))
(define (copies-rows a rows) (-> ((pair Term Term) (seq (pair Term (seq Term)))) rterm)
  (let ((ann (analyzed-rows 0 a (quote ()) rows)))
    (%car
      (spec-owned (cadddr ann) unwatched (ann-kinds ann)
        (fn (st)
          (begin
            (rows-in! st (ann-rows ann))
            (list
              (constant
                (map (fn (d) (map (fn (p) (row-mask (name-type st p))) (cadr d)))
                  (%car (spec-drained st ann (quote ()) 0)))))))))))
(define (rows-given b) (-> (Term) (seq (pair Term (seq Term))))
  (map (fn (r) (%cons (kid r 0) (all-kids (kids-from r 1)))) (all-kids b)))
(define (whole-mixed a names rows)
  (let* ((typed
           (kid
             (%car
               (whole-mix
                 (spine-unknotted (exports-in (lone-tops (on-spine (stated-in (with-records a)) (quote ())) 0) names))
                 rows))
             1))
         (types (types-read (all-kids (kid typed 1)))))
    (Mixed (fold (fn (e n) (match e ((TypeOf _ t _ _ _) (if (%eq? t (quote open)) (%add n 1) n)))) 0 types)
      (kid typed 0) types)))
;; The passes after the last names, each over the whole program, and the types of the names they made.
(define (whole-typed st made) (-> (sxb (pair rterm nametypes)) rterm)
  (let* ((t
           (all-bound
             (firsts-out (fresh-named (ends-in-callees 3 (one-of-each (one-fns (unsent (exports-out (%car made))))))))))
         (types (evident-types (fold export-type (%cdr made) (exports-of (%car made))) t))
         (facts (kinds-near (told-look st) t)))
    (constant
      (list t
        (map (fn (x) (%cons x (type-near (names-or types x NO-TYPE) (value-fact facts x))))
          (names-once (binders-in t (quote ()))))))))
(define (type-near e f) (-> ((pair sym snfact) snfact) (pair sym snfact))
  (let ((g (sn-of-kinds (rd-meet f (%cdr e)) (cadr e)))) (%cons (%car e) (if (%eq (%car g) 0) (%cdr e) g))))
(define NO-TYPE (quote (open 255 0 0)))
(define (names-once xs) (-> (names) names) (map (fn (e) (%car e)) (names-pairs (names-set xs) (quote ()))))
(define (export-type x types) (-> ((pair sym rterm) nametypes) nametypes)
  (let ((r (if (sym? (%cdr x)) (names-get types (%cdr x)) (quote ()))))
    (if (pair? r) (names-put types (%car x) (%cdr r)) types)))
(define (evident-types types t) (-> (nametypes rterm) nametypes)
  (cond
    ((not (pair? t)) types)
    ((quoted? t) types)
    ((%eq? (%car t) (quote let))
     (evident-types (fold (fn (b types) (evident-types (evident-type types (%car b) (cadr b)) (cadr b))) types (cadr t))
       (caddr t)))
    (else (fold-term (fn (x types) (evident-types types x)) types t))))
(define (evident-type types x e) (-> (nametypes sym rterm) nametypes)
  (cond
    ((pair? (names-get types x)) types)
    ((fn-term? e) (names-put types x (%cons (bit-name KIND-NAMES (%car SN-A-FN) 1) SN-A-FN)))
    ((quoted? e)
     (names-put types x (%cons (bit-name KIND-NAMES (sn-kind-bit (%kind (cadr e))) 1) (sn-static (cadr e)))))
    (else types)))
(define (whole-mix a rows)
  (let* ((run (analyzed-with WHOLE-PROGRAM (datum a) (quote ()) rows))
         (ann (%cdr run))
         (shapes (param-shapes (%car run))))
    (spec-owned (cadddr ann) unwatched (ann-kinds ann)
      (fn (st)
        (let* ((dr
                 (begin
                   (rows-in! st (ann-rows ann))
                   (ask! st (list (quote ungiven) shapes))
                   (spec-drained st ann (quote ()) 0)))
               (o (once-made st (tops-shown dr)))
               (s (share-alike st (%car o) (%cdr o)))
               (r (inline-all st (%car s) (%cdr s)))
               (h
                 (%cons (map (fn (d) (list (%car d) (cadr d) (held-words (tidy (caddr d))))) (%car r))
                   (held-words (tidy (%cdr r)))))
               (e (results st (%car h) (%cdr h)))
               (d (if (not (twins? (%car e))) e (share-same st (%car e) (%cdr e)))))
          (list1
            (whole-typed st
              (short-stated st
                (lets-typed st
                  (with-consts st
                    (set-apart st
                      (whole-made st
                        (once-named st
                          (tops-settled (clean st (tops-settled (clean st (whole-term d) 8)) 8)))))))))))))))
(define (lets-typed st t) (-> (sxb rterm) rterm) (begin (let-types st t) t))
(define (let-types st t) (-> (sxb rterm) int)
  (cond
    ((not (pair? t)) 0)
    ((quoted? t) 0)
    ((%eq? (%car t) (quote let))
     (begin (each (fn (b) (let-type st (%car b) (cadr b))) (cadr t)) (let-types st (caddr t))))
    (else (fold-term (fn (x n) (let-types st x)) 0 t))))
(define (let-type st x e) (-> (sxb sym rterm) int)
  (begin
    (let-types st e)
    (if (pair? (name-type st x)) 0 (let ((r (residual-row st e))) (if (pair? r) (row-named! st x r) 0)))))
;; Branches have their final results after specialization and removal of unused results.
(define (residual-row st e) (-> (sxb rterm) trow)
  (cond
    ((tag? e (quote let)) (residual-row st (caddr e)))
    ((fn-term? e) (kind-row (quote fn)))
    ((tag? e (quote if))
     (let ((a (residual-row st (caddr e))) (b (residual-row st (cadddr e)))) (if (same-type? a b) a (quote open))))
    (else (term-type st e))))
(define (set-apart st t) (-> (sxb rterm) rterm)
  (if (tag? t (quote let))
    (let-made
      (each-bind
        (fn (b)
          (if (aside? st (%car b))
            (list (%car b) (under-fn (fn (e) (let-made (quote ((_ (quote apart)))) e)) (cadr b)))
            b))
        (cadr t))
      (set-apart st (caddr t)))
    t))
