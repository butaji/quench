; gen.qc: a deterministic generator of cell-level Blocks for the law tests (Park and Miller's
; minimal standard generator, so a seed names a case set). A pool says which registers a Block
; may use: "nums" holds numbers, "temp" the temporary its tests write; "calls" allows Call nodes
; (the algebras that do not run code). A loop counts a register its body may not write, so every
; generated Block ends.

(define MINSTD-A 48271)
(define MINSTD-M 2147483647)
(define RNG (list 1))
(define (rng-seed! s) (put! RNG 1 s))
(define (rng n)
  (put! RNG 1 (% (* (get RNG 1) MINSTD-A) MINSTD-M))
  (% (get RNG 1) n))

(define LOOP-TRIPS 3)
(define IMM-RANGE 10)
; Constructor choices: a leaf, a seq, an if, a loop, and a call where the pool allows one.
(define SHAPES 4)
(define SHAPES-WITH-CALL 5)
(define SEQ-MAX 3)

(define (pick t) (get t (+ (rng (len t)) 1)))
(define (r n) (list "r" n))

; A number register of the pool that `forbid` (a register bitset) leaves writable, nil when none.
(define (writable pool forbid)
  (let ((free (list)) (nums (get pool "nums")) (i 1))
    (while (<= i (len nums))
      (if (= (& forbid (<< 1 (get nums i))) 0) (put! free (+ (len free) 1) (get nums i)))
      (set! i (+ i 1)))
    (if (> (len free) 0) (pick free) nil)))

(define (gen-const)
  (if (= (rng 2) 0) (list "k" (rng IMM-RANGE)) (list "k" (+ (rng IMM-RANGE) 0.5))))

(define (gen-prim pool forbid)
  (let ((c (rng 4)) (d (writable pool forbid)))
    (cond ((not d) (gen-test pool))
          ((= c 0) (list "prim" "move" (r d) (list "i" (rng IMM-RANGE))))
          ((= c 1) (list "prim" "move" (r d) (r (pick (get pool "nums")))))
          ((= c 2) (list "prim" "arith" (r d) "Arith::Add" (r (pick (get pool "nums")))
                         (if (= (rng 2) 0) (gen-const) (r (pick (get pool "nums"))))))
          (else (gen-test pool)))))

(define (temp pool) (list "t" (get pool "temp")))
(define (gen-test pool)
  (if (= (rng 2) 0)
      (list "prim" "eq" (temp pool) (r (pick (get pool "nums"))) (r (pick (get pool "nums"))))
      (list "prim" "order" (temp pool) "Order::Lt" (r (pick (get pool "nums"))) (r (pick (get pool "nums"))))))

(define (gen-seq d pool forbid)
  (let ((b (list "seq")) (n (+ (rng SEQ-MAX) 1)) (i 1))
    (while (<= i n)
      (put! b (+ i 1) (gen-block (- d 1) pool forbid))
      (set! i (+ i 1)))
    b))

(define (gen-loop d pool forbid)
  (let ((c (writable pool forbid)))
    (if (not c) (gen-test pool) (let ((body (gen-block (- d 1) pool (| forbid (<< 1 c)))))
      (list "seq" (list "prim" "move" (r c) (list "i" 0))
            (list "loop" (list "prim" "order" (temp pool) "Order::Lt" (r c) (list "k" LOOP-TRIPS))
                  (list "seq" body (list "prim" "arith" (r c) "Arith::Add" (r c) (list "i" 1)))))))))

(define (gen-call d pool forbid)
  (list "call" (gen-prim pool forbid) (gen-block (- d 1) pool forbid)))

(define (gen-block d pool forbid)
  (let ((c (if (= d 0) 0 (rng (if (get pool "calls") SHAPES-WITH-CALL SHAPES)))))
    (cond ((= c 0) (gen-prim pool forbid))
          ((= c 1) (gen-seq d pool forbid))
          ((= c 2) (list "if" (gen-test pool) (gen-block (- d 1) pool forbid) (gen-block (- d 1) pool forbid)))
          ((= c 3) (gen-loop d pool forbid))
          (else (gen-call d pool forbid)))))

; A register file: numbers (ints or floats) in every register and temporary, its slots dense.
(define REGS (+ TEMP-BASE 1))
(define (gen-regs)
  (let ((t (table)) (i 1))
    (while (<= i REGS)
      (put! t i (if (= (rng 2) 0) (rng IMM-RANGE) (+ (rng IMM-RANGE) 0.5)))
      (set! i (+ i 1)))
    t))

(define (pool nums temp calls) (record-of (list "nums" nums "temp" temp "calls" calls)))
(define WHOLE (pool '(1 2 3 4 5 6) 0 #f))
(define WHOLE-CALLS (pool '(1 2 3 4 5 6) 0 #t))
(define LEFT (pool '(1 2 3) 0 #f))
(define RIGHT (pool '(4 5 6) 1 #f))
