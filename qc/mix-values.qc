;; legacy: mutates
; mix-values.qc: QuenchCode's multiple values in the specializer (part of mix-spec.qc's program):
; a let-values, a forin, a function's varargs and a return of several values are residual as
; themselves, their variables fresh residual variables.
;
; Lifting: a static value as residual code.

; A static value as residual code. A table is rebuilt where it is evaluated, so each evaluation
; owns its table: a guest may write a list its interpreter built statically (qc-interp's
; (list ...) of constants). Only a subject's quoted literal lifts shared (lift-literal).
(define (lift v)
  (let ((k (kind v)))
    (cond ((= k "string") (code1 "quote" v))
          ((= k "table") (lift-list v))
          ((= k "nil") "nil")
          ((= k "function") (fail "mix: a static function cannot be residual"))
          (else v))))

(define (lift-list t)
  (let ((out (code-open "list")) (i 1))
    (while (<= i (len t))
      (code-add! out (lift (get t i)))
      (set! i (+ i 1)))
    out))

; A subject's quoted literal: one constant every evaluation shares, as the subject wrote it.
(define (lift-literal v) (if (= (kind v) "table") (code1 "quote" v) (lift v)))


; ("VA" slot body): the varargs of the function being specialized, read where (va-all va) is.
; ("VAVIEW" h slot args...): a view of them, (...), (nargs), (get-va i) or (va-from i), as itself.
; ("THROWS" slot args...): a return of all the values; the escape is the function's own.
(define (sd-values e t env st)
  (cond ((= t "VA") (sx (get e 3) (assoc env (get e 2) (list "va" (get st "fnd"))) st))
        ((= t "VAVIEW") (va-ref (get env (get e 3)) st) (prepend (get e 2) (sx-list e 4 env st)))
        ((= t "THROWS") (return-all e env st))
        ((= t "LETV") (let ((b (fresh-all (get e 2) env st)))
                        (code2 "let-values" (tuple2 (get b 1) (sx (get e 3) env st)) (sx (get e 4) (get b 2) st))))
        ((= t "FORIN") (sd-forin e env st))
        ((= t "LETVC") (let ((b (cell-vars e env st)))
                         (code2 "let-values" (tuple2 (get b 1) (sx (get e 4) env st)) (sx (get e 5) (get b 2) st))))
        ((= t "FORINC") (sd-forinc e env st))
        ((= t "ATL") (at-line (sx (get e 2) env st) (sx (get e 3) env st)))
        (else (fail (.. "mix: not a dynamic node: " t)))))

; (at line c): c's code carries its source line; a constant has none to carry.
(define (at-line line c) (if (constant? c) c (code2 "at" line c)))

(define (va-ref va st)
  (if (not (= (get va 2) (get st "fnd"))) (fail "mix: varargs read across a function")))

(define (return-all e env st)
  (let ((k (get env (get e 2))))
    (if (not (and (= (get k 1) "ret") (= (get k 2) (get st "fnd")))) (fail "mix: a return of values crosses a function"))
    (if (= (len e) 2) (code0 "return") (spread (prepend "return*" (sx-list e 3 env st)) st))))

; A fresh residual variable for each slot: (variables, the environment binding them).
(define (fresh-all slots env st)
  (let ((vs (code-table)) (env (copy env)) (i 1))
    (while (<= i (len slots))
      (let ((v (fresh st #f)))
        (code-add! vs v)
        (put! env (get slots i) v))
      (set! i (+ i 1)))
    (list vs env)))

; ("FORIN" slots f s ctl body): a loop, so a break in the body leaves it.
(define (sd-forin e env st)
  (let ((triple (tuple3 (sx (get e 3) env st) (sx (get e 4) env st) (sx (get e 5) env st)))
        (b (fresh-all (get e 2) env st)) (wd (get st "wd")))
    (put! st "wd" (+ wd 1))
    (let ((body (sx (get e 6) (get b 2) st)))
      (put! st "wd" wd)
      (code3 "forin" (get b 1) triple body))))

; ("FORINC" slot params f s ctl body): a forin whose variables are cells (mix-cells.qc).
(define (sd-forinc e env st)
  (let ((triple (tuple3 (sx (get e 4) env st) (sx (get e 5) env st) (sx (get e 6) env st)))
        (b (cell-vars e env st)) (wd (get st "wd")))
    (put! st "wd" (+ wd 1))
    (let ((body (sx (get e 7) (get b 2) st)))
      (put! st "wd" wd)
      (code3 "forin" (get b 1) triple body))))
