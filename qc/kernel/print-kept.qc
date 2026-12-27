;; Printed functions that are kept. What a function becomes hangs on its own form, on which of their parameters the
;; functions it calls
;; read, and on which of them never collect. Its form names the rest of the program only by symbol, so those names are
;; numbered in the
;; order they come: a program that gave them other names, or another program, finds the same function.
;; A piece of a kept function that may lie apart has this many bytes at least.
(define PIECE-LEAST 448)
(define (names-after x) (-> (sym) int) (case x ((%sym word-in) 1) ((call func_addr return_call) 2) ((at) 3) (else 0)))
;; What stands in the file of a function: how long its first part is, a hash over all the rest, the first part, and the
;; code.
(data Row
  (Row (form FormKey) (read PrintRead) (calls CallsTo) (to (seq sym)) (was (seq Was)) (code sym) (built (seq Built))
    (make (-> () Built))))
(cells ROW-FORM ROW-READ ROW-CALLS ROW-TO ROW-WAS ROW-CODE ROW-BUILT ROW-MAKE)
(data Was
  (Was (g int) (info int) (places int) (passed (seq Term)) (to (seq Term)) (calls (seq Term)) (relocs (seq Term))
    (runs (seq Term)) (cuts (seq Term)) (lets (seq Term)) (ops (seq Term)) (turn Term)))
(define (direct-in f) (-> (Fn) (seq sym))
  (rev
    (fold-int
      (fn (n xs)
        (fold (fn (v xs) (let ((x (to-name v))) (if (if (no-name? x) #t (mem? x xs)) xs (%cons x xs)))) xs
          (%load (order-at f n) B-BODY)))
      (quote ()) 0 (order-len f))))
(define (was-read store k) (-> (Store FormKey) (seq (pair Was sym)))
  (kept-read store k
    (fn (h code)
      (let ((int-of (fn (i) (int-in-term (kid h i)))) (all-of (fn (i) (all-kids (kid h i)))))
        (%cons
          (Was (int-of 0) (int-of 1) (int-of 2) (all-of 3) (all-of 4) (all-of 5) (all-of 6) (all-of 7) (all-of 8)
            (all-of 9) (all-of 10) (kid h 11))
          code)))))
(define (kept-row-of store k all make) (-> (Store FormKey (Tab (or int sym) int) (-> () Built)) Row)
  (let ((e (was-read store k)))
    (if (if (pair? e) (%eq (%load (%car (%car e)) 0) (%load k FK-G)) #f)
      (row-found k (%car (%car e)) (%cdr (%car e)) make)
      (let* ((b (make)) (g (%load b 0)))
        (Row k (read-of all g) (CallsTo (%load g F-NAME) (calls-met g)) (direct-in g) (quote ()) "" (list1 b) make)))))
(define (row-found k was code make) (-> (FormKey Was sym (-> () Built)) Row)
  (let ((ns (names-in-order k)) (name (%load k FK-OWN)))
    (match was
      ((Was _ _ places passed to calls _ _ _ _ _ _)
       (Row k
         (PrintRead name places
           (map (fn (p) (Passed (int-in-term (kid p 0)) (name-again ns (kid p 1)) (int-in-term (kid p 2)))) passed))
         (CallsTo name (named-again ns calls)) (named-again ns to) (list1 was) code (quote ()) make)))))
;; What the others say of themselves that this function hangs on.
(define (row-info r names reads calm) (-> (Row (Tab (or int sym) int) Ints64 (Tab (or int sym) int)) int)
  (let ((k (FormKey (tab-new 1) (quote ()) 0 1 2 "")))
    (begin
      (each
        (fn (x)
          (let ((at (hm-or names x -1)))
            (if (%lt at 0) (key-in! k 1) (begin (key-in! k 2) (key-word! k (%load reads at))))))
        (%load r ROW-TO))
      (each (fn (x) (key-in! k (if (calm-at? calm x) 3 4))) (%load (%load r ROW-CALLS) 1))
      (%load k FK-H))))
(define (row-code store r state names reads calm)
  (-> (Store Row int (Tab (or int sym) int) Ints64 (Tab (or int sym) int)) Compiled)
  (let ((info (row-info r names reads calm)) (was (%load r ROW-WAS)))
    (if (if (pair? was) (%eq (%load (%car was) 1) info) #f)
      (row-again r (%car was))
      (let* ((had (%load r ROW-BUILT))
             (b (if (pair? had) (%car had) ((%load r ROW-MAKE))))
             (g (%load b 0))
             (z (if (less-handed! names g reads) (sweep! g) 0))
             (c (Compiled (compiled g state calm PIECE-LEAST) (%load b 1) (%load b 2))))
        (begin (kept-row-kept! store r info c) c)))))
(define (turn-told t) (-> (Turn) (seq int)) (match t ((Turn from n) (list2 from n))))
(define (turn-again t) (-> (Term) Turn) (Turn (int-in-term (kid t 0)) (int-in-term (kid t 1))))
(define (row-again r was) (-> (Row Was) Compiled)
  (let ((ns (names-in-order (%load r ROW-FORM))))
    (match was
      ((Was _ _ _ _ _ _ relocs runs cuts lets ops turn)
       (Compiled
         (Code (%load (%load r ROW-FORM) FK-OWN) (%load r ROW-CODE)
           (map
             (fn (x)
               (Reloc (int-in-term (kid x 0)) (if (%eq (int-in-term (kid x 1)) 1) #t #f) (name-again ns (kid x 2))
                 (int-in-term (kid x 3)) (int-in-term (kid x 4))))
             relocs)
           (map (fn (x) (Run (int-in-term (kid x 0)) (int-in-term (kid x 1)))) runs) (map int-in-term cuts)
           (turn-again turn))
         (named-again ns lets) (named-again ns ops))))))
(define (kept-row-kept! store r info c) (-> (Store Row int Compiled) int)
  (let ((k (%load r ROW-FORM)) (code (%load c 0)))
    (row-saved! store r info
      (list
        (map (fn (x) (list (%load x 0) (if (%load x 1) 1 0) (keyed-name k (%load x 2)) (%load x 3) (%load x 4)))
          (%load code 2))
        (map (fn (x) (list (%load x 0) (%load x 1))) (%load code 3)) (%load code 4) (keyed-names k (%load c 1))
        (keyed-names k (%load c 2)) (turn-told (%load code 5)))
      (%load code 1))))
(define (row-saved! store r info more code) (-> (Store Row int (seq Term) sym) int)
  (let* ((k (%load r ROW-FORM))
         (rd (%load r ROW-READ))
         (head
           (%sys-show
             (app
               (list (%load k FK-G) info (%load rd 1)
                 (map (fn (p) (list (%load p 0) (keyed-name k (%load p 1)) (%load p 2))) (%load rd 2))
                 (keyed-names k (%load r ROW-TO)) (keyed-names k (%load (%load r ROW-CALLS) 1)))
               more))))
    (kept-write! store k head code)))
(define (unit-code-kept store names cx fs state) (-> (Store (seq sym) PCx (seq Term) int) (seq Compiled))
  (let* ((rs (rows-met store names cx fs state)) (at (rows-named rs)) (reads (rows-reads at rs)) (calm (rows-calm rs)))
    (rows-code store rs state at reads calm)))
(define (rows-met store names cx fs state) (-> (Store (seq sym) PCx (seq Term) int) (seq Row))
  (let ((all (marked names)))
    (map
      (fn (f)
        (kept-row-of store (key-of-form all names-after (name-in-term (kid f 1)) (all-kids (kids-from f 2)) state) all
          (fn () (simplified cx f state))))
      fs)))
(define (row-name-of r) (-> (Row) sym) (%load (%load r ROW-READ) 0))
(define (rows-named rs) (-> ((seq Row)) (Tab (or int sym) int))
  (let* ((names (tab-new (len rs))) (y (fold (fn (r k) (begin (tab-set names (row-name-of r) k) (%add k 1))) 0 rs)))
    names))
(define (rows-reads names rs) (-> ((Tab (or int sym) int) (seq Row)) Ints64)
  (read-sets names (map (fn (r) (%load r ROW-READ)) rs)))
(define (rows-calm rs) (-> ((seq Row)) (Tab (or int sym) int))
  (let ((calm (calm-start (map row-name-of rs))))
    (begin (calm-rounds! calm (map (fn (r) (%load r ROW-CALLS)) rs)) calm)))
(define (rows-code-acc store rs state names reads calm acc)
  (-> (Store (seq Row) int (Tab (or int sym) int) Ints64 (Tab (or int sym) int) (seq Compiled)) (seq Compiled))
  (if (pair? rs)
    (rows-code-acc store (%cdr rs) state names reads calm (%cons (row-code store (%car rs) state names reads calm) acc))
    (rev acc)))
(define (rows-code store rs state names reads calm)
  (-> (Store (seq Row) int (Tab (or int sym) int) Ints64 (Tab (or int sym) int)) (seq Compiled))
  (rows-code-acc store rs state names reads calm (quote ())))
(define (code-kept-in dir) (-> (sym) (-> (PCx (seq Term) (seq Term)) (seq Compiled)))
  (let ((store (store-in dir)))
    (fn (cx fs syms) (unit-code-kept store (names-around fs syms) cx fs (num-at cx STATE)))))
(define (names-around fs syms) (-> ((seq Term) (seq Term)) (seq sym))
  (keep (fn (x) (not (own-helper? x)))
    (app (map (fn (f) (name-in-term (kid f 1))) fs) (map (fn (s) (name-in-term (kid s 0))) syms))))
(define (own-helper? x) (-> (sym) truth)
  (if (%lt 2 (%byte-len x)) (if (%eq (%symbyte x 0) 107) (%eq (%symbyte x 1) 113) #f) #f))
