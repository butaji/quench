; laws.qc: the algebra laws as properties over generated Blocks (gen.qc). Each (law-* n s) checks
; n cases from seed s and gives nil, or the first counterexample as text. A law is (l a b s): a
; and b the generated Blocks, s a seed for its own randomness. The cases are drawn in order (each
; seed follows the last), then checked at once on every core (par-map): a law is pure.


(define DEPTH 3)

(define (seq2 a b) (list "seq" a b))
(define (counterexample law a b) (.. law (.. ": " (.. (sexp a) (.. " / " (sexp b))))))

; N cases (a b s) drawn from POOL and seed S, each with the seed its law draws from.
(define (law-cases n pool s) (cases-from n pool s (list)))
(define (cases-from n pool s acc)
  (if (= (len acc) n) acc
      (let ((a (gen-block DEPTH pool 0 s)))
        (let ((b (gen-block DEPTH pool 0 (seed a))))
          (cases-from n pool (seed (rng (seed b) 2)) (conj acc (list (val a) (val b) (seed b))))))))

; The first case, in order, whose verdict is false, as a counterexample to LAW; nil when none is.
(define (first-counterexample law cases verdicts i)
  (cond ((> i (len cases)) nil)
        ((get verdicts i) (first-counterexample law cases verdicts (+ i 1)))
        (else (counterexample law (get (get cases i) 1) (get (get cases i) 2)))))

; LAW over N cases from POOL and seed S, its verdict on a case CASE.
(define (check-cases n law case pool s)
  (let ((cases (law-cases n pool s))) (first-counterexample law cases (par-map case cases) 1)))

; Whether (law i) holds for every register i from 1.
(define (every-reg law x y i)
  (cond ((> i REGS) #t)
        (((global-get law) x y i) (every-reg law x y (+ i 1)))
        (else #f)))

; L1: cost is a monoid homomorphism from Seq to (+, 0).
(define (l1 a b s)
  (and (= (cata COST (seq2 a b) nil) (+ (cata COST a nil) (cata COST b nil)))
       (= (cata COST (list "seq") nil) 0)))
(define (l1-case c) (l1 (get c 1) (get c 2) (get c 3)))
(define (law-l1 n s) (check-cases n "l1" l1-case WHOLE-CALLS s))

; L2: the printer is a functor: the text of (seq a b) is made of a's and b's, and reads back as
; the Block.
(define (l2 a b s)
  (let ((pa (cata PP a nil)) (pb (cata PP b nil)))
    (and (= (cata PP (seq2 a b) nil) (.. "(seq " (.. pa (.. " " (.. pb ")")))))
         (= pa (sexp a))
         (= (sexp (get (qc-read pa) 1)) pa))))
(define (l2-case c) (l2 (get c 1) (get c 2) (get c 3)))
(define (law-l2 n s) (check-cases n "l2" l2-case WHOLE-CALLS s))

; ---- L3, L4: facts ----

; Registers 1..STATIC-REGS are static (their values fixed), the rest dynamic.
(define STATIC-REGS 3)

(define (vary regs) (vary-from regs (+ STATIC-REGS 1)))
(define (vary-from t i) (if (> i REGS) t (vary-from (assoc t i (+ (get t i) 1)) (+ i 1))))

(define (division regs other) (division-from regs other 1 (table)))
(define (division-from regs other i t)
  (if (> i REGS) t
      (division-from regs other (+ i 1)
                     (assoc t i (| (fact-of (get regs i) (> i STATIC-REGS)) (fact-of (get other i) (> i STATIC-REGS)))))))

; L3 (Galois soundness): every value a run reaches is in the concretization of its fact, and a
; static fact's value is the same whatever the dynamic registers hold.
(define (l3 a b s)
  (let ((r1 (val (gen-regs s))))
    (let ((r2 (vary r1)) (facts (division r1 (vary r1))))
      (let ((f (get (fact-fixpoint a facts) 1)) (v1 (ev-value a r1)) (v2 (ev-value a r2)))
        (and (fact-has? f v1) (fact-has? f v2) (every-reg "register-sound?" facts (list r1 r2) 1))))))

(define (register-sound? facts runs i)
  (let ((r1 (get runs 1)) (r2 (get runs 2)))
    (and (fact-has? (get facts i) (get r1 i)) (fact-has? (get facts i) (get r2 i))
         (or (= (fact-bt (get facts i)) DYNAMIC) (= (get r1 i) (get r2 i))))))
(define (l3-case c) (l3 (get c 1) (get c 2) (get c 3)))
(define (law-l3 n s) (check-cases n "l3" l3-case WHOLE s))

; L4: facts only move down the information order: each round's file is above the last.
(define (l4 a b s)
  (let ((r1 (val (gen-regs s))))
    (rounds-descend? (get (fact-fixpoint (seq2 a b) (division r1 (vary r1))) 2) 2)))
(define (rounds-descend? rounds i)
  (cond ((> i (len rounds)) #t)
        ((every-reg "above?" (get rounds (- i 1)) (get rounds i) 1) (rounds-descend? rounds (+ i 1)))
        (else #f)))
(define (above? old new i) (= (| (get old i) (get new i)) (get new i)))
(define (l4-case c) (l4 (get c 1) (get c 2) (get c 3)))
(define (law-l4 n s) (check-cases n "l4" l4-case WHOLE s))

; ---- L6: monoidal commutation ----

; A footprint is sound: a run changes no register outside the Block's writes.
(define (writes-sound? a s)
  (let ((r1 (val (gen-regs s))))
    (every-reg "unwritten?" (list r1 (cata EVAL a r1)) (fp-writes (cata FOOTPRINT a nil)) 1)))
(define (unwritten? runs w i)
  (or (= (get (get runs 1) i) (get (get runs 2) i)) (not (= (& w (reg-bit i)) 0))))

; Blocks with disjoint footprints commute: (seq a b) and (seq b a) leave the same registers. The
; result counts the disjoint pairs checked, or is the counterexample.
(define (law-l6 n s) (let ((cases (l6-cases n s (list)))) (l6-count cases (par-map l6-verdict cases) 1 0)))
(define (l6-cases n s acc)
  (if (= (len acc) n) acc
      (let ((a (gen-block DEPTH LEFT 0 s)))
        (let ((side (rng (seed a) 2)))
          (let ((b (gen-block DEPTH (if (= (val side) 0) RIGHT LEFT) 0 (seed side))))
            (l6-cases n (seed (rng (seed b) 2)) (conj acc (list (val a) (val b) (seed b)))))))))
; A case's verdict: 1 when its Blocks are disjoint and commute, 0 when they are not disjoint, or
; the name of the law it breaks.
(define (l6-verdict c)
  (let ((a (get c 1)) (b (get c 2)) (s (get c 3)))
    (cond ((not (and (writes-sound? a s) (writes-sound? b s))) "l6 writes")
          ((not (fp-disjoint? (cata FOOTPRINT a nil) (cata FOOTPRINT b nil))) 0)
          ((commute? a b s) 1)
          (else "l6"))))
; The disjoint pairs counted, or the first broken case's counterexample.
(define (l6-count cases verdicts i disjoint)
  (cond ((> i (len cases)) disjoint)
        ((= (kind (get verdicts i)) "string") (counterexample (get verdicts i) (get (get cases i) 1) (get (get cases i) 2)))
        (else (l6-count cases verdicts (+ i 1) (+ disjoint (get verdicts i))))))

(define (commute? a b s)
  (let ((r1 (val (gen-regs s))))
    (every-reg "same-reg?" (cata EVAL (seq2 a b) r1) (cata EVAL (seq2 b a) r1) 1)))
(define (same-reg? r1 r2 i) (= (get r1 i) (get r2 i)))

; ---- hylo ----

; Seeds are integers: n < 2 a leaf, else a seq of n - 1 and n - 2 (the Fibonacci tree).
(define (fib-shape n) (if (< n 2) "prim" "seq"))
(define (fib-arity n) 2)
(define (fib-kid n i) (- n i))
(define (fib-leaf n) (list "prim" "move" (list "r" 1) (list "i" n)))
(define FIB (record-of '("shape" "fib-shape" "arity" "fib-arity" "kid" "fib-kid" "leaf" "fib-leaf")))
(define (fib-int-leaf n) n)
(define FIB-SIZE (record-of '("shape" "fib-shape" "arity" "fib-arity" "kid" "fib-kid" "leaf" "fib-int-leaf")))
(define (size-leaf leaf ctx) 1)
(define SIZE (record-of '("prim" "size-leaf" "seq-unit" "cost-unit" "seq-cat" "cost-add")))
