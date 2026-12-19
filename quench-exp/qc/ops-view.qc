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
; Each prim's kind (prims.qc): which uses are guards; and its fast-path cost in Ir.
(define PRIM-KIND (table))
(define PRIM-COST (table))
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

; The forms of qc/ops/*.qc and qc/budgets.qc as data: defops, defblocks, the defprims' kinds and
; costs, and the budgets.
(define (load-ops! forms)
  (let ((i 1))
    (while (<= i (len forms))
      (let ((d (get forms i)))
        (cond ((= (get d 1) "defop") (load-defop! d))
              ((= (get d 1) "defblock") (put! DEFBLOCKS (get (get d 2) 1) d))
              ((= (get d 1) "defprim") (put! PRIM-KIND (get d 2) (get d 3)) (put! PRIM-COST (get d 2) (get d 5)))
              ((= (get d 1) "defbudget") (put! BUDGETS (get d 2) (record-of (list "limit" (get d 3) "unit" (get d 4) "owner" (get d 5)))))))
      (set! i (+ i 1)))))

; ---- the coalgebra ----

(define OPS-SHAPES (record-of '("prim" "prim" "block" "prim" "seq" "seq" "rt" "seq" "call" "seq" "if" "if" "or" "if")))
(define (ops-shape b) (get OPS-SHAPES (get b 1)))

(define (ops-arity b)
  (cond ((= (get b 1) "call") (+ (len (call-args b)) 2))
        ((= (get OPS-SHAPES (get b 1)) "if") 3)
        (else (- (len b) 1))))

(define (ops-kid b i)
  (let ((h (get b 1)))
    (cond ((= h "call") (call-kid b i))
          ((= h "or") (if (= i 1) (get b 2) (if (= i 2) EMPTY (get b 3))))
          ((= h "if") (or (get b (+ i 1)) EMPTY))
          (else (get b (+ i 1))))))

; A call's kids: its nested-prim arguments (evaluated first), a ("block" name) leaf naming the
; defblock, then the defblock's body.
(define (call-args b)
  (let ((out (list)) (i 3))
    (while (<= i (len b))
      (if (and (= (kind (get b i)) "table") (= (get (get b i) 1) "prim")) (put! out (+ (len out) 1) (get b i)))
      (set! i (+ i 1)))
    out))

(define (call-kid b i)
  (let ((args (call-args b)))
    (cond ((<= i (len args)) (get args i))
          ((= i (+ (len args) 1)) (list "block" (get b 2)))
          (else (let ((d (get DEFBLOCKS (get b 2))))
                  (subst (get d 3) (rest (get d 2) 2) (call-values b)))))))

; A call's arguments as its body sees them: a nested prim's value, ("v" i) for the i-th, already
; computed (so its prims count once), any other argument itself.
(define (call-values b)
  (let ((out (list)) (n 0) (i 3))
    (while (<= i (len b))
      (let ((a (get b i)))
        (if (nested-prim? a)
            (do (set! n (+ n 1)) (put! out (- i 2) (list "v" n)))
            (put! out (- i 2) a)))
      (set! i (+ i 1)))
    out))

(define (ops-leaf b) b)
(define OPS (record-of '("shape" "ops-shape" "arity" "ops-arity" "kid" "ops-kid" "leaf" "ops-leaf")))

; ---- queries ----

; An op's cost: one dispatch to the next cell, and its Block's fast path with the prims that end
; a chain (goto, enter, done) free, as that dispatch pays for whichever it takes.
(define DISPATCH "goto")
(define OP-CTX (record-of (list "free" (record-of '("goto" #t "enter" #t "done" #t)))))
(define (cost-of op) (+ (get PRIM-COST DISPATCH) (hylo COST OPS (get OP-BLOCKS op) OP-CTX)))

; Block b, when its static cost is within n Ir; else the build fails.
(define (budget n b)
  (let ((c (hylo COST OPS b nil)))
    (if (> c n) (fail (.. "budget: " (.. (sexp b) (.. " costs " (.. c (.. " Ir, over " n))))))
    b)))

; The fast-path cost of a cell-level Block, an op's Block or any other.
(define (block-cost b) (hylo COST OPS b nil))

; ---- DEPS: what the algebras read beyond a Block ----
;
; The prims a Block applies and the defblocks it calls, transitively: the inputs (with the algebra
; sources) a builder keys a Block's cached results by.
(define (deps-leaf leaf ctx)
  (let ((out (set-of (get leaf 2))) (i 3))
    (while (<= i (len leaf))
      (if (nested-prim? (get leaf i)) (set! out (set-union out (deps-leaf (get leaf i) ctx))))
      (set! i (+ i 1)))
    out))
(define (deps-if c t e ctx) (set-union c (set-union t e)))
(define (deps-loop c b ctx) (set-union c b))
(define DEPS (record-of '("prim" "deps-leaf" "seq-unit" "no-set" "seq-cat" "set-union" "call-unit" "no-set"
                          "call-cat" "set-union" "if" "deps-if" "loop" "deps-loop")))
(define (block-deps b) (joined-list (set-names (hylo DEPS OPS b nil))))
(define (joined-list names) ((get table "sort") names) names)
