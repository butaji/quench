; algebras.qc: the domains of cell-level Blocks, each an algebra for fold.qc given as data. Adding
; a domain is adding an algebra, never a traversal.
;
; - COST: the static cost in Ir, summed from the Prim costs of src/vm/prim.rs's PRIMS (PRIM-COST,
;   exposed by the VM); a monoid homomorphism on Seq (law L1);
; - PP: s-expression text, a functor from Blocks to text (L2);
; - FOOTPRINT: the registers a Block reads and writes, one word (L6);
; - FACTS: the binding-time and kind lattice (L3, L4);
; - EVAL: the value, over a register file (the control algebra: If and Loop run).

; ---- operands ----

(define (operand-reg? o) (or (= (get o 1) "r") (= (get o 1) "t")))
; Prims whose first operand is read: a store writes through its table register, not to it.
(define STORES (record-of '("FieldSet" #t "IndexSet" #t "Branch" #t "Next" #t)))
(define (writes-first? leaf) (and (> (len leaf) 2) (= (get (get leaf 3) 1) "r") (not (get STORES (get leaf 2)))))
; The operands a leaf reads start after its destination, when it has one.
(define (first-read leaf) (if (writes-first? leaf) 4 3))

; ---- COST ----

(define (cost-prim leaf ctx) (get PRIM-COST (get leaf 2)))
(define (cost-unit ctx) 0)
(define (cost-add a b) (+ a b))
; The worst path: the test, the branch, and the dearer arm.
(define (cost-if c t e ctx) (+ (+ c (get PRIM-COST "Branch")) (if (> t e) t e)))
; One trip: the test, the body and the back edge.
(define (cost-loop c b ctx) (+ (+ c b) (get PRIM-COST "Next")))
(define (cost-call-unit ctx) (+ (get PRIM-COST "PushFrame") (get PRIM-COST "PopFrame")))
(define COST (record-of '("prim" "cost-prim" "seq-unit" "cost-unit" "seq-cat" "cost-add" "call-unit" "cost-call-unit"
                          "call-cat" "cost-add" "if" "cost-if" "loop" "cost-loop")))

; ---- PP ----

(define (sexp v)
  (if (= (kind v) "table")
      (let ((s "(") (i 1))
        (while (<= i (len v))
          (set! s (.. s (.. (if (> i 1) " " "") (sexp (get v i)))))
          (set! i (+ i 1)))
        (.. s ")"))
      (.. "" v)))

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
; One word: register n read is bit n, written is bit n + REG-BITS. Union is |, so the footprint
; of any composition is the union of its parts'.

(define REG-BITS 32)
(define (reg-bit n) (<< 1 n))
(define (fp-reads f) (& f (- (reg-bit REG-BITS) 1)))
(define (fp-writes f) (>> f REG-BITS))

(define (fp-leaf leaf ctx)
  (let ((f (if (writes-first? leaf) (<< (reg-bit (get (get leaf 3) 2)) REG-BITS) 0)) (i (first-read leaf)))
    (while (<= i (len leaf))
      (if (operand-reg? (get leaf i)) (set! f (| f (reg-bit (get (get leaf i) 2)))))
      (set! i (+ i 1)))
    f))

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
; The register file is the context; each Prim writes its destination and is its value. A test is
; truthy as QuenchCode's.

(define (ev-operand o regs)
  (if (operand-reg? o) (get regs (get o 2)) (get o 2)))

(define (ev-add a b) (+ a b))
(define (ev-eq a b) (= a b))
(define (ev-less a b) (< a b))
(define (ev-first a b) a)
(define EV-OPS (record-of '("Arith" "ev-add" "Eq" "ev-eq" "Order" "ev-less" "Imm" "ev-first" "SetReg" "ev-first"
                            "Reg" "ev-first")))

(define (ev-leaf leaf regs)
  (let ((i (first-read leaf)))
    (let ((v ((global-get (get EV-OPS (get leaf 2))) (ev-operand (get leaf i) regs)
              (if (< i (len leaf)) (ev-operand (get leaf (+ i 1)) regs) nil))))
      (if (writes-first? leaf) (put! regs (get (get leaf 3) 2) v))
      v)))

(define (ev-unit ctx) nil)
(define (ev-last a b) b)
(define (ev-test v) v)
(define EVAL (record-of '("prim" "ev-leaf" "seq-unit" "ev-unit" "seq-cat" "ev-last" "test" "ev-test")))

; ---- FACTS ----
;
; A fact is one word: DYNAMIC (bit 0) when the value is not known before run time, and one bit per
; kind the value may have. Facts join by |: the powerset of kinds times {static, dynamic}, whose
; concretization holds every value of a listed kind (law L3). An abstract register file maps
; each register to its fact; a write joins into it, so facts only move down the information
; order (law L4), and the analysis repeats until nothing changes.

(define DYNAMIC 1)
(define KINDS '("int" "float" "boolean" "nil" "string" "table" "function"))
(define KIND-BIT
  (let ((t (table)) (i 1))
    (while (<= i (len KINDS))
      (put! t (get KINDS i) (<< DYNAMIC i))
      (set! i (+ i 1)))
    t))

(define (fact-of v dyn) (| (get KIND-BIT (kind v)) (if dyn DYNAMIC 0)))
(define (fact-has? f v) (not (= (& f (get KIND-BIT (kind v))) 0)))
(define (fact-kinds f) (& f (~ DYNAMIC)))
(define (fact-bt f) (& f DYNAMIC))

(define (fa-operand o regs)
  (cond ((operand-reg? o) (get (get regs "regs") (get o 2)))
        (else (fact-of (get o 2) #f))))

; A sum's kinds: int only when both may be ints, float when either may be a float.
(define (fa-add a b)
  (let ((int (get KIND-BIT "int")) (float (get KIND-BIT "float")))
    (| (| (fact-bt a) (fact-bt b))
       (| (if (= (& (& a b) int) 0) 0 int) (if (= (& (| a b) float) 0) 0 float)))))

(define (fa-test a b) (| (| (fact-bt a) (fact-bt b)) (get KIND-BIT "boolean")))
(define (fa-first a b) a)
(define FA-OPS (record-of '("Arith" "fa-add" "Eq" "fa-test" "Order" "fa-test" "Imm" "fa-first" "SetReg" "fa-first"
                            "Reg" "fa-first")))

; The context: "regs" the abstract register file, "pc" DYNAMIC when a test the region depends on
; is, "changed" whether a write moved a fact.
(define (fa-leaf leaf ctx)
  (let ((i (first-read leaf)))
    (let ((f (| (get ctx "pc")
                ((global-get (get FA-OPS (get leaf 2))) (fa-operand (get leaf i) ctx)
                 (if (< i (len leaf)) (fa-operand (get leaf (+ i 1)) ctx) 0)))))
      (if (writes-first? leaf) (fa-write ctx (get (get leaf 3) 2) f))
      f)))

(define (fa-write ctx n f)
  (let ((regs (get ctx "regs")))
    (let ((old (get regs n)))
      (if (not (= (| old f) old))
          (do (put! regs n (| old f)) (put! ctx "changed" #t))))))

(define (fa-unit ctx) (get KIND-BIT "nil"))
(define (fa-last a b) b)
; A dynamic test makes everything after it in the region dynamic: the next round's pc.
(define (fa-control c ctx)
  (if (not (= (fact-bt c) 0)) (if (= (get ctx "pc") 0) (do (put! ctx "pc" DYNAMIC) (put! ctx "changed" #t)))))
(define (fa-if c t e ctx) (fa-control c ctx) (| (fact-bt c) (| t e)))
(define (fa-loop c b ctx) (fa-control c ctx) (| (fact-bt c) (get KIND-BIT "nil")))
(define FACTS (record-of '("prim" "fa-leaf" "seq-unit" "fa-unit" "seq-cat" "fa-last" "call-unit" "fa-unit"
                           "call-cat" "fa-last" "if" "fa-if" "loop" "fa-loop")))

; The facts of block b from the abstract register file `regs`: rounds of the fold until no fact
; moves, each round's file recorded in `trace` (for L4). The result is the block's own fact.
(define (fact-fixpoint b regs trace)
  (let ((ctx (record-of (list "regs" regs "pc" 0 "changed" #t))) (f nil))
    (while (get ctx "changed")
      (put! ctx "changed" #f)
      (set! f (cata FACTS b ctx))
      (if trace (put! trace (+ (len trace) 1) (fact-copy regs))))
    f))

(define (fact-copy regs)
  (let ((t (table)) (i 1))
    (while (<= i (len regs))
      (put! t i (get regs i))
      (set! i (+ i 1)))
    t))
