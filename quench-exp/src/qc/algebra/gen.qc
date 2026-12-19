; gen.qc: a deterministic generator of cell-level Blocks for the law tests (Park and Miller's
; minimal standard generator, so a seed names a case set). A generator is a function of a seed
; whose value is (v seed'): what it made and the seed after it (the state monad, threaded by
; hand). A pool says which registers a Block may use: "nums" holds numbers, "temp" the temporary
; its tests write; "calls" allows Call nodes (the algebras that do not run code). A loop counts a
; register its body may not write, so every generated Block ends.

(pure

(define MINSTD-A 48271)
(define MINSTD-M 2147483647)
(define (made v s) (list v s))
(define (val g) (get g 1))
(define (seed g) (get g 2))

; A number below n.
(define (rng s n)
  (let ((s2 (% (* s MINSTD-A) MINSTD-M)))
    (made (% s2 n) s2)))

(define LOOP-TRIPS 3)
(define IMM-RANGE 10)
; Constructor choices: a leaf, a seq, an if, a loop, and a call where the pool allows one.
(define SHAPES 4)
(define SHAPES-WITH-CALL 5)
(define SEQ-MAX 3)

(define (pick t s) (let ((g (rng s (len t)))) (made (get t (+ (val g) 1)) (seed g))))
(define (r n) (list "r" n))

; The number registers of the pool that `forbid` (a register bitset) leaves writable.
(define (writable-from nums forbid i out)
  (cond ((> i (len nums)) out)
        ((= (& forbid (<< 1 (get nums i))) 0) (writable-from nums forbid (+ i 1) (conj out (get nums i))))
        (else (writable-from nums forbid (+ i 1) out))))
; One of them, nil when none.
(define (writable pool forbid s)
  (let ((free (writable-from (get pool "nums") forbid 1 (list))))
    (if (> (len free) 0) (pick free s) (made nil s))))

(define (gen-const s)
  (let ((g (rng s 2)) (k (rng (seed (rng s 2)) IMM-RANGE)))
    (made (list "k" (if (= (val g) 0) (val k) (+ (val k) 0.5))) (seed k))))

; A register operand of the pool's numbers.
(define (gen-reg pool s) (let ((g (pick (get pool "nums") s))) (made (r (val g)) (seed g))))

(define (gen-prim pool forbid s)
  (let ((c (rng s 4)))
    (let ((d (writable pool forbid (seed c))))
      (cond ((or (not (val d)) (= (val c) 3)) (gen-test pool (seed d)))
            ((= (val c) 0) (let ((i (rng (seed d) IMM-RANGE))) (made (list "prim" "move" (r (val d)) (list "i" (val i))) (seed i))))
            ((= (val c) 1) (let ((a (gen-reg pool (seed d)))) (made (list "prim" "move" (r (val d)) (val a)) (seed a))))
            (else (gen-add (val d) pool (seed d)))))))

(define (gen-add d pool s)
  (let ((a (gen-reg pool s)))
    (let ((c (rng (seed a) 2)))
      (let ((b (if (= (val c) 0) (gen-const (seed c)) (gen-reg pool (seed c)))))
        (made (list "prim" "arith" (r d) "Arith::Add" (val a) (val b)) (seed b))))))

(define (temp pool) (list "t" (get pool "temp")))
(define (gen-test pool s)
  (let ((c (rng s 2)))
    (let ((a (gen-reg pool (seed c))))
      (let ((b (gen-reg pool (seed a))))
        (made (if (= (val c) 0)
                  (list "prim" "eq" (temp pool) (val a) (val b))
                  (list "prim" "order" (temp pool) "Order::Lt" (val a) (val b)))
              (seed b))))))

(define (gen-seq d pool forbid s)
  (let ((n (rng s SEQ-MAX)))
    (gen-kids d pool forbid (+ (val n) 1) (made (list "seq") (seed n)))))
; n more kids appended to the seq g holds.
(define (gen-kids d pool forbid n g)
  (if (= n 0) g
      (let ((k (gen-block (- d 1) pool forbid (seed g))))
        (gen-kids d pool forbid (- n 1) (made (conj (val g) (val k)) (seed k))))))

(define (gen-loop d pool forbid s)
  (let ((c (writable pool forbid s)))
    (if (not (val c)) (gen-test pool (seed c))
        (let ((body (gen-block (- d 1) pool (| forbid (<< 1 (val c))) (seed c))) (n (r (val c))))
          (made (list "seq" (list "prim" "move" n (list "i" 0))
                      (list "loop" (list "prim" "order" (temp pool) "Order::Lt" n (list "k" LOOP-TRIPS))
                            (list "seq" (val body) (list "prim" "arith" n "Arith::Add" n (list "i" 1)))))
                (seed body))))))

(define (gen-call d pool forbid s)
  (let ((f (gen-prim pool forbid s)))
    (let ((a (gen-block (- d 1) pool forbid (seed f))))
      (made (list "call" (val f) (val a)) (seed a)))))

(define (gen-if d pool forbid s)
  (let ((c (gen-test pool s)))
    (let ((t (gen-block (- d 1) pool forbid (seed c))))
      (let ((e (gen-block (- d 1) pool forbid (seed t))))
        (made (list "if" (val c) (val t) (val e)) (seed e))))))

; A Block of depth at most d.
(define (gen-block d pool forbid s)
  (let ((c (if (= d 0) (made 0 s) (rng s (if (get pool "calls") SHAPES-WITH-CALL SHAPES)))))
    (cond ((= (val c) 0) (gen-prim pool forbid (seed c)))
          ((= (val c) 1) (gen-seq d pool forbid (seed c)))
          ((= (val c) 2) (gen-if d pool forbid (seed c)))
          ((= (val c) 3) (gen-loop d pool forbid (seed c)))
          (else (gen-call d pool forbid (seed c))))))

; A register file: numbers (ints or floats) in every register and temporary, its slots dense.
(define REGS (+ TEMP-BASE 1))
(define (gen-regs s) (gen-regs-from 1 (made (table) s)))
(define (gen-regs-from i g)
  (if (> i REGS) g
      (let ((c (rng (seed g) 2)))
        (let ((k (rng (seed c) IMM-RANGE)))
          (gen-regs-from (+ i 1) (made (assoc (val g) i (if (= (val c) 0) (val k) (+ (val k) 0.5))) (seed k)))))))

(define (pool nums temp calls) (record-of (list "nums" nums "temp" temp "calls" calls)))
(define WHOLE (pool '(1 2 3 4 5 6) 0 #f))
(define WHOLE-CALLS (pool '(1 2 3 4 5 6) 0 #t))
(define LEFT (pool '(1 2 3) 0 #f))
(define RIGHT (pool '(4 5 6) 1 #f)))
