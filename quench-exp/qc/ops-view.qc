; ops-view.qc: the op Blocks of qc/ops/*.qc as a coalgebra for fold.qc, so every algebra folds the
; definitions the handlers are printed from: (cost-of "AddI") is COST folded over AddI's Block.
;
; The ops' forms map onto F: (prim ...) is a leaf; (seq b...) Seq; (if g t [e]) If; (or g e) If
; with an empty then, the guard's success being the fast path; (rt b...), the exact runtime
; fallback, a Seq; (call name arg...) the defblock's body with its parameters bound, which the
; handler inlines. An op's Block is its family's with the row's arguments for the parameters.

(pure

(define EMPTY (list "seq"))
; The budget of qc/budgets.qc named `name`: its limit.
(define (budget-limit name) (get (get BUDGETS name) "limit"))

; Tree t with each parameter name ps[i] replaced by as[i].
(define (subst t ps as)
  (cond ((= (kind t) "table") (subst-from t ps as 1 (table)))
        ((= (kind t) "string") (subst-name t ps as 1))
        (else t)))
(define (subst-from t ps as i out)
  (if (> i (len t)) out (subst-from t ps as (+ i 1) (assoc out i (subst (get t i) ps as)))))

(define (subst-name s ps as i)
  (cond ((> i (len ps)) s)
        ((= (get ps i) s) (get as i))
        (else (subst-name s ps as (+ i 1)))))

(define (rest t i) (rest-from t i (list)))
(define (rest-from t i out) (if (> i (len t)) out (rest-from t (+ i 1) (conj out (get t i)))))

; ---- the model: the forms of qc/ops/*.qc and qc/budgets.qc as data ----
;
; A fold over the forms: the op Blocks by name (OP-BLOCKS) in order (OP-NAMES), the defblocks
; (DEFBLOCKS), each prim's kind (prims.qc, which uses are guards) and fast-path cost in Ir
; (PRIM-KIND, PRIM-COST), and each budget by name with its limit, unit and owner (BUDGETS). The
; host binds each field as the global of its name.
(define (ops-model forms)
  (ops-from forms 1 (record-of (list "OP-BLOCKS" (table) "OP-NAMES" (list) "DEFBLOCKS" (table)
                                     "PRIM-KIND" (table) "PRIM-COST" (table) "BUDGETS" (table)))))
(define (ops-from forms i m) (if (> i (len forms)) m (ops-from forms (+ i 1) (ops-add m (get forms i)))))

(define (ops-add m d)
  (let ((h (get d 1)))
    (cond ((= h "defop") (load-defop m d))
          ((= h "defblock") (model-put m "DEFBLOCKS" (get (get d 2) 1) d))
          ((= h "defprim") (model-put (model-put m "PRIM-KIND" (get d 2) (get d 3)) "PRIM-COST" (get d 2) (get d 5)))
          ((= h "defbudget") (model-put m "BUDGETS" (get d 2) (record-of (list "limit" (get d 3) "unit" (get d 4) "owner" (get d 5)))))
          (else m))))
(define (model-put m field k v) (assoc m field (assoc (get m field) k v)))

; (defop (family param...) block row...): each row (OP arg...) an op; no rows, the family is one.
(define (load-defop m d)
  (if (< (len d) 4) (add-op m (get (get d 2) 1) (get d 3)) (defop-rows m d 4)))
(define (defop-rows m d i)
  (if (> i (len d)) m
      (defop-rows (add-op m (get (get d i) 1) (subst (get d 3) (rest (get d 2) 2) (rest (get d i) 2))) d (+ i 1))))
(define (add-op m name block)
  (model-put (assoc m "OP-NAMES" (conj (get m "OP-NAMES") name)) "OP-BLOCKS" name block))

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
(define (call-args b) (call-args-from b 3 (list)))
(define (call-args-from b i out)
  (cond ((> i (len b)) out)
        ((nested-prim? (get b i)) (call-args-from b (+ i 1) (conj out (get b i))))
        (else (call-args-from b (+ i 1) out))))

(define (call-kid b i)
  (let ((args (call-args b)))
    (cond ((<= i (len args)) (get args i))
          ((= i (+ (len args) 1)) (list "block" (get b 2)))
          (else (let ((d (get DEFBLOCKS (get b 2))))
                  (subst (get d 3) (rest (get d 2) 2) (call-values b)))))))

; A call's arguments as its body sees them: a nested prim's value, ("v" i) for the i-th, already
; computed (so its prims count once), any other argument itself.
(define (call-values b) (call-values-from b 3 0 (list)))
(define (call-values-from b i n out)
  (cond ((> i (len b)) out)
        ((nested-prim? (get b i)) (call-values-from b (+ i 1) (+ n 1) (conj out (list "v" (+ n 1)))))
        (else (call-values-from b (+ i 1) n (conj out (get b i))))))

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
(define (deps-leaf leaf ctx) (deps-from leaf ctx 3 (set-of (get leaf 2))))
(define (deps-from leaf ctx i out)
  (cond ((> i (len leaf)) out)
        ((nested-prim? (get leaf i)) (deps-from leaf ctx (+ i 1) (set-union out (deps-leaf (get leaf i) ctx))))
        (else (deps-from leaf ctx (+ i 1) out))))
(define (deps-if c t e ctx) (set-union c (set-union t e)))
(define (deps-loop c b ctx) (set-union c b))
(define DEPS (record-of '("prim" "deps-leaf" "seq-unit" "no-set" "seq-cat" "set-union" "call-unit" "no-set"
                          "call-cat" "set-union" "if" "deps-if" "loop" "deps-loop")))
(define (block-deps b) (joined-list (set-names (hylo DEPS OPS b nil))))
(define (joined-list names) ((get table "sort") names) names))
