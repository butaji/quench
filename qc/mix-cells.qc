;; legacy: mutates
; mix-cells.qc: functions and cells in the specializer (part of mix-spec.qc's program). A cell is a residual
; variable. Whether anything assigns it is a static fact its interpreter states ((cell e name mut));
; an immutable one keeps every fact proved about its value (a guard, a copy of an atom) for its
; whole scope, and an assignment to it is a specialization error.

; ("CELL" slot init body): a cell is a residual variable.
(define (sd-cell e env st)
  (let ((c (sx (get e 3) env st)) (v (fresh-named st (sv (get e 6) env st) (sv (get e 5) env st))))
    (code2 "let" (tuple1 (tuple2 v c)) (sx (get e 4) (assoc env (get e 2) (list "cell" v)) st))))

; ("CELLD" slot init body) and ("STEALD" slot param body): a cell some residual value holds is a
; run-time box, (list c).
(define (sd-box c slot body env st)
  (let ((v (fresh st #f)))
    (code2 "let" (tuple1 (tuple2 v (code1 "list" c))) (sx body (assoc env slot v) st))))

; A cell its interpreter declared immutable is never assigned: its facts were kept on that word.
(define (sd-cset v c st)
  (if (get (get st "mut") v)
      (code2 "set!" v c)
      (fail (.. "mix: an immutable cell is assigned: " v))))

; ("STEAL" slot param body): the cell is the variable of a parameter nothing else reads.
(define (sd-steal e env st)
  (let ((v (get env (get e 3))))
    (if (sv (get e 6) env st) (put! (get st "mut") v #t))
    (name-var v (sv (get e 5) env st) st)
    (sx (get e 4) (assoc env (get e 2) (list "cell" v)) st)))

; ("FN" slots assigned body vararg)
(define (sd-fn e env st)
  (let ((params (code-table)) (env (copy env)) (i 1))
    (while (<= i (len (get e 2)))
      (let ((v (fresh st (get (get e 3) i))))
        (code-add! params v)
        (put! env (get (get e 2) i) v))
      (set! i (+ i 1)))
    (if (get e 5) (code-add! params "..."))
    (fn-residual params (get e 4) env st)))

; The residual fn of `params` and body node `body`: a function of its own, in no loop.
(define (fn-residual params body env st)
  (let ((fnd (get st "fnd")) (wd (get st "wd")))
    (put! st "fnd" (+ fnd 1))
    (put! st "wd" 0)
    (let ((c (sx body env st)))
      (put! st "fnd" fnd)
      (put! st "wd" wd)
      (code2 "fn" params c))))

; ("FNC" slot params vararg body): a function whose parameters the static list (name mut rest)
; names, each a cell over its parameter's variable; the slot holds the list of the cells.
(define (sd-fnc e env st)
  (let ((b (cell-vars e env st)))
    (if (get e 4) (code-add! (get b 1) "..."))
    (fn-residual (get b 1) (get e 5) (get b 2) st)))

; A fresh residual variable for each parameter of node e's static list (name mut rest), each a
; cell: (variables, the environment with the list of the cells in e's slot).
(define (cell-vars e env st)
  (let ((vs (code-table)) (cells (table)) (p (sv (get e 3) env st)))
    (while p
      (let ((v (fresh-named st (get p 2) (get p 1))))
        (code-add! vs v)
        (push cells (list "cell" v)))
      (set! p (get p 3)))
    (list vs (assoc env (get e 2) cells))))
