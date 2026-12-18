; mix-cells.qc: cells in the specializer (part of mix-spec.qc's program). A cell is a residual
; variable. Whether anything assigns it is a static fact its interpreter states ((cell e name mut));
; an immutable one keeps every fact proved about its value (a guard, a copy of an atom) for its
; whole scope, and an assignment to it is a specialization error.

; ("CELL" slot init body): a cell is a residual variable.
(define (sd-cell e env st)
  (let ((c (sx (get e 3) env st)) (v (fresh st (sv (get e 6) env st))))
    (name-var v (sv (get e 5) env st) st)
    (put! env (get e 2) (list "cell" v))
    (list "let" (list (list v c)) (sx (get e 4) env st))))

; A cell its interpreter declared immutable is never assigned: its facts were kept on that word.
(define (sd-cset v c st)
  (if (get (get st "mut") v)
      (list "set!" v c)
      (fail (.. "mix: an immutable cell is assigned: " v))))

; ("STEAL" slot param body): the cell is the variable of a parameter nothing else reads.
(define (sd-steal e env st)
  (let ((v (get env (get e 3))))
    (if (sv (get e 6) env st) (put! (get st "mut") v #t))
    (name-var v (sv (get e 5) env st) st)
    (put! env (get e 2) (list "cell" v))
    (sx (get e 4) env st)))
