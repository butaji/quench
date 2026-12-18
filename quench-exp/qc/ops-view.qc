; ops-view.qc: the op Blocks of qc/ops/*.qc as a coalgebra for fold.qc, so every algebra folds the
; definitions the handlers are printed from: (cost-of "AddI") is COST folded over AddI's Block.
;
; The ops' forms map onto F: (prim ...) is a leaf; (seq b...) Seq; (if g t [e]) If; (or g e) If
; with an empty then, the guard's success being the fast path; (rt b...), the exact runtime
; fallback, a Seq; (call name arg...) the defblock's body with its parameters bound, which the
; handler inlines. An op's Block is its family's with the row's arguments for the parameters.

(define EMPTY (list "seq"))
(define OP-BLOCKS (table))
(define DEFBLOCKS (table))
(define OP-NAMES (list))
; Each prim's kind (prims.qc): which uses are guards.
(define PRIM-KIND (table))
; Each budget of qc/budgets.qc by name: its limit, unit and owner.
(define BUDGETS (table))
(define (budget-limit name) (get (get BUDGETS name) "limit"))

; Tree t with each parameter name ps[i] replaced by as[i].
(define (subst t ps as)
  (cond ((= (kind t) "table")
         (let ((out (table)) (i 1))
           (while (<= i (len t))
             (put! out i (subst (get t i) ps as))
             (set! i (+ i 1)))
           out))
        ((= (kind t) "string") (subst-name t ps as 1))
        (else t)))

(define (subst-name s ps as i)
  (cond ((> i (len ps)) s)
        ((= (get ps i) s) (get as i))
        (else (subst-name s ps as (+ i 1)))))

(define (rest t i)
  (let ((out (list)))
    (while (<= i (len t))
      (put! out (+ (len out) 1) (get t i))
      (set! i (+ i 1)))
    out))

; (defop (family param...) block row...): each row (OP arg...) an op; no rows, the family is one.
(define (load-defop! d)
  (let ((head (get d 2)) (block (get d 3)) (i 4))
    (if (< (len d) 4) (add-op! (get head 1) block))
    (while (<= i (len d))
      (let ((row (get d i)))
        (add-op! (get row 1) (subst block (rest head 2) (rest row 2))))
      (set! i (+ i 1)))))

(define (add-op! name block)
  (put! OP-BLOCKS name block)
  (put! OP-NAMES (+ (len OP-NAMES) 1) name))

; The forms of qc/ops/*.qc and qc/budgets.qc as data: defops, defblocks, the defprims' kinds (their
; costs are PRIM-COST's rows) and the budgets.
(define (load-ops! forms)
  (let ((i 1))
    (while (<= i (len forms))
      (let ((d (get forms i)))
        (cond ((= (get d 1) "defop") (load-defop! d))
              ((= (get d 1) "defblock") (put! DEFBLOCKS (get (get d 2) 1) d))
              ((= (get d 1) "defprim") (put! PRIM-KIND (get d 2) (get d 3)))
              ((= (get d 1) "defbudget") (put! BUDGETS (get d 2) (record-of (list "limit" (get d 3) "unit" (get d 4) "owner" (get d 5)))))))
      (set! i (+ i 1)))))

; ---- the coalgebra ----

(define OPS-SHAPES (record-of '("prim" "prim" "seq" "seq" "rt" "seq" "call" "seq" "if" "if" "or" "if")))
(define (ops-shape b) (get OPS-SHAPES (get b 1)))

(define (ops-arity b)
  (cond ((= (get b 1) "call") (+ (len (call-args b)) 1))
        ((= (get OPS-SHAPES (get b 1)) "if") 3)
        (else (- (len b) 1))))

(define (ops-kid b i)
  (let ((h (get b 1)))
    (cond ((= h "call") (call-kid b i))
          ((= h "or") (if (= i 1) (get b 2) (if (= i 2) EMPTY (get b 3))))
          ((= h "if") (or (get b (+ i 1)) EMPTY))
          (else (get b (+ i 1))))))

; A call's kids: its nested-prim arguments (evaluated first), then the defblock's body.
(define (call-args b)
  (let ((out (list)) (i 3))
    (while (<= i (len b))
      (if (and (= (kind (get b i)) "table") (= (get (get b i) 1) "prim")) (put! out (+ (len out) 1) (get b i)))
      (set! i (+ i 1)))
    out))

(define (call-kid b i)
  (let ((args (call-args b)))
    (if (<= i (len args))
        (get args i)
        (let ((d (get DEFBLOCKS (get b 2))))
          (subst (get d 3) (rest (get d 2) 2) (rest b 3))))))

(define (ops-leaf b) b)
(define OPS (record-of '("shape" "ops-shape" "arity" "ops-arity" "kid" "ops-kid" "leaf" "ops-leaf")))

; ---- queries ----

(define (cost-of op) (hylo COST OPS (get OP-BLOCKS op) nil))

; Block b, when its static cost is within n Ir; else the build fails.
(define (budget n b)
  (let ((c (hylo COST OPS b nil)))
    (if (> c n) (fail (.. "budget: " (.. (sexp b) (.. " costs " (.. c (.. " Ir, over " n))))))
    b)))
