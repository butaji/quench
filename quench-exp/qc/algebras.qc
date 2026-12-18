; algebras.qc: the domains of cell-level Blocks, each an algebra for fold.qc given as data. Adding
; a domain is adding an algebra, never a traversal.
;
; - COST: the fast path's static cost in Ir, summed from the prim costs of qc/ops/prims.qc (PRIM-COST, which
;   the VM exposes from vm::ops::PRIMS); a monoid homomorphism on Seq (law L1);
; - CODE: every arm's cost, fallbacks included (a code-size measure);
; - PP: s-expression text, a functor from Blocks to text (L2);
; - FOOTPRINT: the registers a Block reads and writes, one word (L6);
; - FACTS: the binding-time and kind lattice (L3, L4);
; - EVAL: the value, threading a register file (the control algebra: If and Loop run).

(pure)

; ---- operands ----
;
; A leaf is (prim NAME ARG...) as qc/ops/*.qc writes it: an argument is an operand leaf, (r n) a
; register, (t n) a temporary, (k c) a constant, (i n) an immediate, (n x) a number, (j d) a jump
; target, (p a) a pointer, (s c) a cache; a nested (prim ...) whose value it is; or a parameter
; atom (an Arith::Add, vm, base). A prim whose first argument is a register or a temporary writes
; it, but a store's, which it writes through.

; A temporary's slot in a register file: after the registers.
(define TEMP-BASE 16)
(define (operand-slot o)
  (cond ((not (= (kind o) "table")) nil)
        ((= (get o 1) "r") (get o 2))
        ((= (get o 1) "t") (+ TEMP-BASE (get o 2)))
        (else nil)))
(define (nested-prim? o) (and (= (kind o) "table") (= (get o 1) "prim")))
(define STORES (record-of '("field-set" #t "index-set" #t "set-list" #t "upval-set" #t)))
(define (writes-first? leaf) (and (> (len leaf) 2) (operand-slot (get leaf 3)) (not (get STORES (get leaf 2)))))
; The arguments a leaf reads start after its destination, when it has one.
(define (first-read leaf) (if (writes-first? leaf) 4 3))

; The value arguments of a leaf from i on, each mapped by `f` (a global function's name, called
; with the argument and ctx); parameter atoms are skipped. At most two: the prims' arity.
(define (leaf-args leaf ctx f) (leaf-args-from leaf ctx f (first-read leaf) (list)))
(define (leaf-args-from leaf ctx f i out)
  (cond ((> i (len leaf)) out)
        ((= (kind (get leaf i)) "table") (leaf-args-from leaf ctx f (+ i 1) (conj out ((global-get f) (get leaf i) ctx))))
        (else (leaf-args-from leaf ctx f (+ i 1) out))))

; ---- COST ----

; A leaf's cost: its prim's and its nested prims' (only prims cost: a view's other leaves, a
; defblock's name, are free). A ctx may name prims whose cost is counted
; elsewhere ("free": an op's ends, paid once as its dispatch).
(define (cost-prim leaf ctx)
  (cost-nested leaf ctx 3 (if (or (not (= (get leaf 1) "prim")) (and ctx (get (get ctx "free") (get leaf 2)))) 0 (get PRIM-COST (get leaf 2)))))
(define (cost-nested leaf ctx i c)
  (cond ((> i (len leaf)) c)
        ((nested-prim? (get leaf i)) (cost-nested leaf ctx (+ i 1) (+ c (cost-prim (get leaf i) ctx))))
        (else (cost-nested leaf ctx (+ i 1) c))))
(define (cost-unit ctx) 0)
(define (cost-add a b) (+ a b))
; The fast path: a guard holds, so an If costs its test and its then-arm (an (or g e)'s is
; empty); the exact runtime fallback is CODE's, not COST's.
(define (cost-if c t e ctx) (+ c t))
; One trip: the test, the body and the back edge.
(define (cost-loop c b ctx) (+ (+ c b) (get PRIM-COST "goto")))
; A call of a defblock is its body, inlined: no frame.
(define COST (record-of '("prim" "cost-prim" "seq-unit" "cost-unit" "seq-cat" "cost-add" "call-unit" "cost-unit"
                          "call-cat" "cost-add" "if" "cost-if" "loop" "cost-loop")))

; CODE: every arm's prims, the fallbacks included: what printing the Block emits, in prim cost
; units (a code-size budget's measure).
(define (code-if c t e ctx) (+ c (+ t e)))
(define (code-loop c b ctx) (+ c b))
(define CODE (record-of '("prim" "cost-prim" "seq-unit" "cost-unit" "seq-cat" "cost-add" "call-unit" "cost-unit"
                          "call-cat" "cost-add" "if" "code-if" "loop" "code-loop")))

; ---- PP ----

(define (sexp v) (if (= (kind v) "table") (.. (sexp-from v 1 "(") ")") (.. "" v)))
(define (sexp-from v i s)
  (if (> i (len v)) s (sexp-from v (+ i 1) (.. s (.. (if (> i 1) " " "") (sexp (get v i)))))))

(define (pp-leaf leaf ctx) (sexp leaf))
(define (pp-seq ctx) "(seq")
(define (pp-call ctx) "(call")
(define (pp-cat acc r) (.. acc (.. " " r)))
(define (pp-end acc ctx) (.. acc ")"))
(define (pp-if c t e ctx) (.. "(if " (.. c (.. " " (.. t (.. " " (.. e ")")))))))
(define (pp-loop c b ctx) (.. "(loop " (.. c (.. " " (.. b ")")))))
(define PP (record-of '("prim" "pp-leaf" "seq-unit" "pp-seq" "seq-cat" "pp-cat" "seq-end" "pp-end" "call-unit" "pp-call"
                        "call-cat" "pp-cat" "call-end" "pp-end" "if" "pp-if" "loop" "pp-loop")))

; ---- FOOTPRINT ----
;
; One word: register n read! is bit n, written is bit n + REG-BITS. Union is |, so the footprint
; of any composition is the union of its parts'.

(define REG-BITS 32)
(define (reg-bit n) (<< 1 n))
(define (fp-reads f) (& f (- (reg-bit REG-BITS) 1)))
(define (fp-writes f) (>> f REG-BITS))

(define (fp-leaf leaf ctx)
  (fp-from leaf ctx (first-read leaf) (if (writes-first? leaf) (<< (reg-bit (operand-slot (get leaf 3))) REG-BITS) 0)))
(define (fp-from leaf ctx i f)
  (if (> i (len leaf)) f (fp-from leaf ctx (+ i 1) (| f (fp-operand (get leaf i) ctx)))))
(define (fp-operand o ctx)
  (cond ((nested-prim? o) (fp-leaf o ctx))
        ((operand-slot o) (reg-bit (operand-slot o)))
        (else 0)))

(define (fp-unit ctx) 0)
(define (fp-union a b) (| a b))
(define (fp-if c t e ctx) (| c (| t e)))
(define (fp-loop c b ctx) (| c b))
(define FOOTPRINT (record-of '("prim" "fp-leaf" "seq-unit" "fp-unit" "seq-cat" "fp-union" "call-unit" "fp-unit"
                               "call-cat" "fp-union" "if" "fp-if" "loop" "fp-loop")))

; Blocks a and b commute when neither writes a register the other touches.
(define (fp-disjoint? a b)
  (and (= (& (fp-writes a) (| (fp-reads b) (fp-writes b))) 0) (= (& (fp-writes b) (fp-reads a)) 0)))

; ---- EVAL ----
;
; A control algebra: the register file is the context it threads. Each Prim makes the file with
; its destination written and its value as "last", which a test reads (truthy as QuenchCode's).

(define (ev-operand o regs) (if (operand-slot o) (get regs (operand-slot o)) (get o 2)))

(define (ev-add a b) (+ a b))
(define (ev-eq a b) (= a b))
(define (ev-less a b) (< a b))
(define (ev-first a b) a)
; The generated Blocks' prims: arith adds (Arith::Add), order is Order::Lt.
(define EV-OPS (record-of '("arith" "ev-add" "eq" "ev-eq" "order" "ev-less" "move" "ev-first")))

(define (ev-leaf leaf regs)
  (let ((args (leaf-args leaf regs "ev-operand")))
    (let ((v ((global-get (get EV-OPS (get leaf 2))) (get args 1) (get args 2))))
      (assoc (if (writes-first? leaf) (assoc regs (operand-slot (get leaf 3)) v) regs) "last" v))))

(define (ev-test regs) (get regs "last"))
(define EVAL (record-of '("prim" "ev-leaf" "test" "ev-test")))
; The value of Block b run from register file regs.
(define (ev-value b regs) (ev-test (cata EVAL b regs)))

; ---- FACTS ----
;
; A fact is one word: DYNAMIC (bit 0) when the value is not known before run time, and one bit per
; kind the value may have. Facts join by |: the powerset of kinds times {static, dynamic}, whose
; concretization holds every value of a listed kind (law L3). An abstract register file maps
; each register to its fact; a write joins into it, so facts only move down the information
; order (law L4), and the analysis repeats until nothing changes.

(define DYNAMIC 1)
(define KINDS '("int" "float" "boolean" "nil" "string" "table" "function"))
(define (kind-bits t i) (if (> i (len KINDS)) t (kind-bits (assoc t (get KINDS i) (<< DYNAMIC i)) (+ i 1))))
(define KIND-BIT (kind-bits (table) 1))

(define (fact-of v dyn) (| (get KIND-BIT (kind v)) (if dyn DYNAMIC 0)))
(define (fact-has? f v) (not (= (& f (get KIND-BIT (kind v))) 0)))
(define (fact-kinds f) (& f (~ DYNAMIC)))
(define (fact-bt f) (& f DYNAMIC))

(define (fa-operand o ctx)
  (if (operand-slot o) (get (get ctx "regs") (operand-slot o)) (fact-of (get o 2) #f)))

; A sum's kinds: int only when both may be ints, float when either may be a float.
(define (fa-add a b)
  (let ((int (get KIND-BIT "int")) (float (get KIND-BIT "float")))
    (| (| (fact-bt a) (fact-bt b))
       (| (if (= (& (& a b) int) 0) 0 int) (if (= (& (| a b) float) 0) 0 float)))))

(define (fa-test a b) (| (| (fact-bt a) (fact-bt b)) (get KIND-BIT "boolean")))
(define (fa-first a b) a)
(define FA-OPS (record-of '("arith" "fa-add" "eq" "fa-test" "order" "fa-test" "move" "fa-first")))

; A round of the analysis reads the abstract register file of the round before, "regs" with "pc"
; DYNAMIC when a test the region depends on is, and folds each node to (fact writes dyn): its
; fact, the facts it writes (register -> fact) and whether a test in it is dynamic. The next round
; joins the writes in, until nothing moves (the least fixpoint, as Jacobi iteration).
(define (fa-node f w d) (list f w d))
(define (fa-fact r) (get r 1))
(define (fa-writes r) (get r 2))
(define (fa-dyn r) (get r 3))
(define (fa-dyn-test? c) (not (= (fact-bt (fa-fact c)) 0)))

(define (fa-leaf leaf ctx)
  (let ((args (leaf-args leaf ctx "fa-operand")))
    (let ((f (| (get ctx "pc") ((global-get (get FA-OPS (get leaf 2))) (get args 1) (or (get args 2) 0)))))
      (fa-node f (if (writes-first? leaf) (assoc (table) (operand-slot (get leaf 3)) f) (table)) #f))))

; Facts joined: b's into a.
(define (fa-join a b) (fa-join-from a b (next b nil)))
(define (fa-join-from a b k)
  (if (= k nil) a (fa-join-from (assoc a k (| (or (get a k) 0) (get b k))) b (next b k))))

(define (fa-unit ctx) (fa-node (get KIND-BIT "nil") (table) #f))
(define (fa-last a b) (fa-node (fa-fact b) (fa-join (fa-writes a) (fa-writes b)) (or (fa-dyn a) (fa-dyn b))))
; A Loop's value is its last test's, which ends it.
(define (fa-if c t e ctx)
  (fa-node (| (fact-bt (fa-fact c)) (| (fa-fact t) (fa-fact e)))
           (fa-join (fa-join (fa-writes c) (fa-writes t)) (fa-writes e))
           (or (fa-dyn-test? c) (or (fa-dyn c) (or (fa-dyn t) (fa-dyn e))))))
(define (fa-loop c b ctx)
  (fa-node (fa-fact c) (fa-join (fa-writes c) (fa-writes b))
           (or (fa-dyn-test? c) (or (fa-dyn c) (fa-dyn b)))))
(define FACTS (record-of '("prim" "fa-leaf" "seq-unit" "fa-unit" "seq-cat" "fa-last" "call-unit" "fa-unit"
                           "call-cat" "fa-last" "if" "fa-if" "loop" "fa-loop")))

; Block b analyzed from the abstract register file regs: (fact rounds), its own fact and every
; round's file in order (for L4), the last one the fixpoint.
(define (fact-fixpoint b regs) (fact-rounds b regs 0 (list regs)))
(define (fact-rounds b regs pc rounds)
  (let ((r (cata FACTS b (record-of (list "regs" regs "pc" pc)))))
    (let ((next-regs (fa-join regs (fa-writes r))) (next-pc (if (fa-dyn r) DYNAMIC pc)))
      (if (and (= next-pc pc) (not (fa-moves? regs (fa-writes r) (next (fa-writes r) nil))))
          (list (fa-fact r) rounds)
          (fact-rounds b next-regs next-pc (conj rounds next-regs))))))
; Whether joining writes w into regs moves a fact, from key k on.
(define (fa-moves? regs w k)
  (cond ((= k nil) #f)
        ((not (= (| (or (get regs k) 0) (get w k)) (or (get regs k) 0))) #t)
        (else (fa-moves? regs w (next w k)))))

(define (fact-copy regs) (copy regs))
