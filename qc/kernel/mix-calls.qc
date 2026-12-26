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
    ((copies-rows) (copies-rows a (map (fn (r) (%cons (kid r 0) (all-kids (kids-from r 1)))) (all-kids b))))
    ((lined) (let ((rows (call-givens b))) (spec-lined finish (bta a (heads rows)) rows)))
    ((reversed) (let ((rows (call-givens b))) (spec-reversed (bta a (heads rows)) rows)))
    ((watched) (mix-watched a (call-givens b)))
    ((extern-watched) (mix-extern-watched a (call-givens b)))
    ((bta) (bta a (texts-in b)))
    ((bta-extern) (bta-extern a (texts-in b)))
    ((whole-in-file) (%sys-write (name-in-term (kid b 0)) (mixed-text (whole-mixed a (texts-in (kids-from b 1))))))
    ((whole) (match (whole-mixed a (texts-in b)) ((Mixed t) t)))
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
  (let ((ann (analyzed-rows 0 a (quote ()) (quote ()) rows)))
    (%car
      (spec-owned (cadddr ann) unwatched (ann-kinds ann)
        (fn (st)
          (begin
            (rows-in! st (ann-rows ann))
            (list
              (constant
                (map (fn (d) (map (fn (p) (row-mask (name-type st p))) (cadr d)))
                  (%car (spec-drained st ann (quote ()) 0)))))))))))
(define (whole-mixed a names)
  (Mixed
    (all-bound
      (firsts-out
        (fresh-named
          (ends-in-callees 3
            (one-of-each
              (one-fns
                (unsent
                  (exports-out
                    (whole-mix
                      (spine-unknotted
                        (exports-in (lone-tops (on-spine (stated-in (with-records a)) (quote ())) 0) names)))))))))))))
(define (whole-mix a) (-> (rterm) rterm)
  (let* ((run (analyzed WHOLE-PROGRAM (datum a) (quote ()) (quote ())))
         (ann (%cdr run))
         (shapes (param-shapes (%car run))))
    (%car
      (spec-owned (cadddr ann) unwatched (ann-kinds ann)
        (fn (st)
          (let* ((dr (begin (ask! st (list (quote ungiven) shapes)) (spec-drained st ann (quote ()) 0)))
                 (o (once-made st (tops-shown dr)))
                 (s (share-alike st (%car o) (%cdr o)))
                 (r (inline-all st (%car s) (%cdr s)))
                 (h
                   (%cons (map (fn (d) (list (%car d) (cadr d) (held-words (tidy (caddr d))))) (%car r))
                     (held-words (tidy (%cdr r)))))
                 (e (results st (%car h) (%cdr h)))
                 (d (if (not (twins? (%car e))) e (share-same st (%car e) (%cdr e)))))
            (short-stated st
              (with-consts st
                (set-apart st
                  (whole-made st
                    (once-named st (tops-settled (clean st (tops-settled (clean st (whole-term d) 8)) 8)))))))))))))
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
