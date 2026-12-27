;; What the collector must find, and where. The code after each call is the frame's map: `test eax, imm32`, which does
;; nothing when it is run
;; and which the collector reads by the return address. So the roots are what the register assigner itself keeps over a
;; call, and no other list of them exists.
;; Every value has a kind: SAFE is no pointer, or one the program holds for good; REF is a word that may be followed;
;; PART is an address made from a REF by adding to it,
;; good while that REF is held; UNKNOWN is a value nobody said anything about.
;; That a word is a number may be true of one way only: a value said to be a word elsewhere stays one.
;; A number with the tag of numbers is one, whatever it was reckoned from. What is made by masks and shifts is a number:
;; nothing is read or written through one, so none can be an address the collector does not know.
(define HELD-NONE 0)
(define HELD-SAFE 1)
(define HELD-REF 2)
(define HELD-PART 3)
(define HELD-UNKNOWN 4)
(define (said? v k) (-> (Ins int) truth) (not (%eq (%and (%load v I-KIND) k) 0)))
(define (kind-now cs v) (-> (Ints64 Ins) int) (if (none? v) HELD-SAFE (%load cs (%load v I-N))))
(define (kind-join a b) (-> (int int) int)
  (cond ((%eq a b) a) ((%le a HELD-SAFE) (max-int a b)) ((%le b HELD-SAFE) a) (else HELD-UNKNOWN)))
(define (kind-sum a b) (-> (int int) int)
  (cond
    ((if (%eq a HELD-UNKNOWN) #t (%eq b HELD-UNKNOWN)) HELD-UNKNOWN)
    ((if (%le a HELD-SAFE) (%le b HELD-SAFE) #f) (max-int a b))
    (else HELD-PART)))
(define (kind-made cs v) (-> (Ints64 Ins) int)
  (case (i-op v)
    ((const sym word func icmp fcmp over srem sdiv ushr imul ineg toi fcvt_to_sint_sat uextend) HELD-SAFE)
    ((band bor bxor ishl sshr)
     (if (if (op-is? v (quote bor)) (konst-is? (i-b v) (%shl -1 48)) (shifts-out? v))
       HELD-SAFE
       (if (if (%eq (kind-now cs (i-a v)) HELD-PART) #t (%eq (kind-now cs (i-b v)) HELD-PART)) HELD-PART HELD-SAFE)))
    ((load) (if (%lt (%load v I-SIZE) 8) HELD-SAFE HELD-UNKNOWN))
    ((iadd isub addv subv) (kind-sum (kind-now cs (i-a v)) (kind-now cs (i-b v))))
    (else HELD-UNKNOWN)))
;; A word shifted left by more than the bits above an address has lost the address.
(define (shifts-out? v) (-> (Ins) truth)
  (if (op-is? v (quote ishl)) (if (konst? (i-b v)) (%lt 16 (%and (i-imm (i-b v)) 63)) #f) #f))
(define (held-kind-of v k) (-> (Ins int) int)
  (if (%eq (%load v I-KIND) 0) (if (float-form? v) HELD-SAFE k) (held-as-said v k)))
(define (held-as-said v k) (-> (Ins int) int)
  (cond
    ((if (float-form? v) #t (said? v KIND-KEPT)) HELD-SAFE)
    ((said? v KIND-NUMBER) HELD-SAFE)
    ((said? v KIND-REF) (if (%eq k HELD-SAFE) k HELD-REF))
    ((if (said? v KIND-WORD)
       (cond ((%eq k HELD-REF) #t) ((%eq k HELD-UNKNOWN) (said? v (%or KIND-RAW KIND-ANY))) (else (said? v KIND-ANY)))
       #f)
     (if (%eq k HELD-SAFE) k HELD-REF))
    ((if (said? v KIND-ONE-WAY) (%eq k HELD-UNKNOWN) #f) (if (said? v KIND-RAW) HELD-SAFE HELD-REF))
    ((said? v KIND-RAW) (if (if (%eq k HELD-PART) #t (%eq k HELD-REF)) HELD-PART HELD-SAFE))
    ((said? v KIND-ANY) (if (%eq k HELD-SAFE) k HELD-REF))
    (else k)))
(define (kind-given cs b p) (-> (Ints64 Blk Ins) int)
  (if (%le (%load b B-AT) 0)
    HELD-UNKNOWN
    (fold
      (fn (w k)
        (if (%lt (%load (%car w) B-AT) 0) k (kind-join k (kind-now cs (arg-at (edge-args (%cdr w)) (i-imm p))))))
      HELD-NONE (%load b B-PREDS))))
(define (kind-put! cs v k changed) (-> (Ints64 Ins int bool) bool)
  (fills cs)
  (if (%eq (%load cs (%load v I-N)) k) changed (begin (%store cs (%load v I-N) k) #t)))
(define (kind-param cs b p) (-> (Ints64 Blk Ins) int) (held-kind-of p (kind-given cs b p)))
;; Every value stands behind what it is made of, but for what a loop hands back to its head: only there can a round
;; leave work.
(define (kind-rounds! f cs) (-> (Fn Ints64) int)
  (fills cs)
  (begin
    (each-ordered
      (fn (b)
        (begin
          (each (fn (p) (begin (kind-put! cs p (kind-param cs b p) #f) 0)) (%load b B-PARAMS))
          (each (fn (v) (begin (kind-put! cs v (held-kind-of v (kind-made cs v)) #f) 0)) (%load b B-BODY))))
      f)
    (if
      (any-int?
        (fn (j)
          (let ((b (order-at f j)))
            (if (handed-back? b)
              (any? (fn (p) (not (%eq (kind-now cs p) (kind-param cs b p)))) (%load b B-PARAMS))
              #f)))
        0 (order-len f))
      (kind-rounds! f cs)
      0)))
(define (handed-back? b) (-> (Blk) bool) (any? (fn (w) (%le (%load b B-AT) (%load (%car w) B-AT))) (%load b B-PREDS)))
(define (kinds-settled! f) (-> (Fn) int)
  (changes f)
  (let ((cs (arr (%load f F-IDS) HELD-NONE)) (z (preds! f)))
    (begin
      (kind-rounds! f cs)
      (each-ordered
        (fn (b)
          (begin
            (each (fn (p) (kind-kept! f cs p)) (%load b B-PARAMS))
            (each (fn (v) (kind-kept! f cs v)) (%load b B-BODY))))
        f)
      0)))
;; A value whose kind nobody said stops the print, and so does a name that holds an address into an object: neither
;; could the collector follow.
(define (kind-kept! f cs v) (-> (Fn Ints64 Ins) int)
  (changes v)
  (let ((k (kind-now cs v)))
    (cond
      ((%lt k HELD-PART) (begin (%store v I-KIND k) 0))
      ((if (%eq k HELD-UNKNOWN) (gives? v) #f) (fail (kindless f v (quote nobody-said))))
      ((if (%eq k HELD-PART) (said? v KIND-WORD) #f) (fail (kindless f v (quote a-name-holds-an-address))))
      (else (begin (%store v I-KIND k) 0)))))
(define (gives? v) (-> (Ins) truth) (case (i-op v) ((store fill brif jump ret tail trap prefetch) #f) (else #t)))
(define (kindless f v why) (-> (Fn Ins sym) (seq Term))
  (list (quote no-kind) (quote machine-code) (%load f F-NAME) why (i-op v) (%load v I-NAME) (i-imm v) (op-text (i-a v))
    (op-text (i-b v))))
(define (op-text v) (-> (Ins) sym) (if (none? v) (quote -) (i-op v)))
(define (holds? v) (-> (Ins) truth)
  (case (i-op v) ((const sym word func fconst) #f) (else (%lt HELD-SAFE (%load v I-KIND)))))
(define (ref? v) (-> (Ins) truth) (%eq (%load v I-KIND) HELD-REF))
;; Which functions never collect: all that this unit has, until one calls what was given to it, what lies outside, or
;; one that collects.
(define (called-of v) (-> (Ins) sym)
  (case (i-op v)
    ((call) (if (%load v I-FIXED) "" (%load v I-NAME)))
    ((call_indirect) (quote kq.given))
    ((tail)
     (cond ((%load v I-FIXED) "") ((op-is? (i-a v) (quote func)) (%load (i-a v) I-NAME)) (else (quote kq.given))))
    (else "")))
(define (calm-at? calm x) (-> ((Tab (or int sym) int) sym) truth) (if (no-name? x) #t (not (%eq (hm-or calm x 0) 0))))
(define (collects? calm v) (-> ((Tab (or int sym) int) Ins) truth) (not (calm-at? calm (called-of v))))
(data CallsTo (CallsTo (name sym) (to (seq sym))))
(define (calm-start names) (-> ((seq sym)) (Tab (or int sym) int))
  (marked (%cons (quote kq_fault) (%cons (quote kq_sys) (app (CALM-HELPERS) names)))))
(define (loud-in? calm f) (-> ((Tab (or int sym) int) Fn) truth)
  (any-int? (fn (k) (any? (fn (v) (collects? calm v)) (%load (order-at f k) B-BODY))) 0 (order-len f)))
(define (calls-met f) (-> (Fn) (seq sym))
  (fold-int
    (fn (k xs)
      (fold (fn (v xs) (let ((x (called-of v))) (if (if (no-name? x) #t (mem? x xs)) xs (%cons x xs)))) xs
        (%load (order-at f k) B-BODY)))
    (quote ()) 0 (order-len f)))
;; A call out of KNOWN collects whatever the others say, so whether such a function is calm needs no list. Its code
;; does: each call in it is made for what the other one is.
(define (print-calls-of known f) (-> ((Tab (or int sym) int) Fn) CallsTo)
  (CallsTo (%load f F-NAME) (if (loud-in? known f) (quote (kq.given)) (calls-met f))))
(define (calm-rounds! calm cs) (-> ((Tab (or int sym) int) (seq CallsTo)) int)
  (fills calm)
  (if
    (fold
      (fn (c changed)
        (let ((x (%load c 0)))
          (if (if (calm-at? calm x) (any? (fn (to) (not (calm-at? calm to))) (%load c 1)) #f)
            (begin (tab-set calm x 0) #t)
            changed)))
      #f cs)
    (calm-rounds! calm cs)
    0))
;; The values held so far: what a block is given, and each value as it is made.
(define (held-from! g b) (-> (Gx Blk) int)
  (changes g)
  (begin
    (%store g G-HELD (keep holds? (%load b B-PARAMS)))
    (each-live (fn (v _) (if (holds? v) (begin (%store g G-HELD (%cons v (%load g G-HELD))) 0) 0)) g b)
    (homes-held! g b)))
(define (held-too! g v) (-> (Gx Ins) int)
  (changes g)
  (if (if (folded? v) #f (holds? v)) (begin (%store g G-HELD (%cons v (%load g G-HELD))) 0) 0))
(define (held-now! g) (-> (Gx) (seq Ins))
  (changes g)
  (let ((vs (keep read-later? (%load g G-HELD)))) (begin (%store g G-HELD vs) vs)))
;; A helper keeps the registers, but the collector looks into slots alone.
(define (held-saved! g vs) (-> (Gx (seq Ins)) int)
  (changes g)
  (each (fn (v) (if (if (ref? v) (has-reg? v) #f) (save! g v) 0)) vs))
(define MAP-CODE 169)
(define MAP-SIZE-BITS 13)
(define MAP-HELPER 1)
(define MAP-ENTRY 2)
(define (map-from way) (-> (int) int) (if (%eq way 1) 20 16))
(define (map-bits ss from to) (-> ((seq int) int int) int)
  (fold (fn (s bits) (if (within? s from (%sub to 1)) (%or bits (%shl 1 (%sub s from))) bits)) 0 ss))
(define (map-words g vs) (-> (Gx (seq Ins)) (seq int))
  (let* ((ss (fold (fn (v ss) (if (if (ref? v) (%load v I-SAVED) #f) (%cons (%load v I-SLOT) ss) ss)) (quote ()) vs))
         (top (fold max-int -1 ss))
         (at0 (map-from (%load (%load g G-F) F-WAY)))
         (first (%sub 31 at0)))
    (map-rest ss first top (%shl (map-bits ss 0 first) at0))))
(define (map-rest ss from top n) (-> ((seq int) int int int) (seq int))
  (if (%lt top from)
    (list1 n)
    (%cons (%or n (%shl 1 31)) (map-rest ss (%add from 31) top (map-bits ss from (%add from 31))))))
(define (write-map! g ns) (-> (Gx (seq int)) int) (changes g) (each (fn (n) (begin (byte! g MAP-CODE) (four! g n))) ns))
(define (map! g b vs) (-> (Gx Blk (seq Ins)) int)
  (changes g)
  (begin (%store g G-MAPS (%cons (%cons (%add (g-num g GN-AT) 1) b) (%load g G-MAPS))) (write-map! g (map-words g vs))))
;; ARM64 stores an explicit pointer below SP. Grow maps backwards from the literal pool
;; so every offset stays valid as more maps and literals arrive.
(define (stack-reloc? r) (-> (Reloc) truth) (if (%eq? (%load r 2) "") (if (%load r 1) #f (%lt (%load r 3) 0)) #f))
(define (map-space ms) (-> ((seq (pair int (seq int)))) int) (if (pair? ms) (%car (%car ms)) 0))
(define (same-map? a b) (-> ((seq int) (seq int)) truth)
  (if (pair? a) (if (pair? b) (if (%eq (%car a) (%car b)) (same-map? (%cdr a) (%cdr b)) #f) #f) (%null? b)))
(define (map-distance ms ns) (-> ((seq (pair int (seq int))) (seq int)) int)
  (cond ((%null? ms) 0) ((same-map? ns (%cdr (%car ms))) (map-space ms)) (else (map-distance (%cdr ms) ns))))
(define (stack-map! g ns) (-> (Gx (seq int)) int)
  (changes g)
  (let* ((ms (%load g G-STACK-MAPS)) (d (map-distance ms ns)))
    (if (%eq d 0)
      (let ((next (%add (map-space ms) (%mul 5 (len ns)))))
        (begin (%store g G-STACK-MAPS (%cons (%cons next ns) ms)) (%sub 0 next)))
      (%sub 0 d))))
;; The size of the frame is known when all of the function is written.
(define (map-patch! bytes at words tag save-bits) (-> (sym int int int int) int)
  (let ((low (%or (%shl words 2) tag)))
    (begin
      (if (%lt words (%shl 1 MAP-SIZE-BITS)) 0 (fail (quote frame-too-big)))
      (%byte-set bytes at (%and low 255))
      (%byte-set bytes (%add at 1) (%or (%and (%symbyte bytes (%add at 1)) 128) (%shr low 8)))
      (if (%lt save-bits 0)
        0
        (begin (%byte-set bytes (%add at 2) (%or (%and (%symbyte bytes (%add at 2)) 240) save-bits)) 0)))))
(define (maps-patch! g framed unframed tag save-bits) (-> (Gx int int int int) int)
  (changes g)
  (if (arm64?)
    (begin
      (each
        (fn (m)
          (let ((at (g-num g GN-AT)))
            (begin (write-map! g (%cdr m)) (map-patch! (%load g G-BYTES) (%add at 1) framed tag save-bits))))
        (%load g G-STACK-MAPS))
      (g-num! g GN-MAP-END (g-num g GN-AT)))
    (let ((bytes (%load g G-BYTES)))
      (each (fn (m) (map-patch! bytes (%car m) (if (frame-of (%cdr m)) framed unframed) tag save-bits))
        (%load g G-MAPS)))))
(define (maps-sized! g way needs frame saves) (-> (Gx int truth int int) int)
  (changes g)
  (let ((w (%shr frame 3)) (a64 (if (arm64?) 1 0)))
    (case way
      ((1)
       (if needs
         (maps-patch! g w 0 MAP-HELPER (%add saves a64))
         (let ((leaf (%add saves w))) (maps-patch! g leaf leaf 0 -1))))
      ((2) (maps-patch! g (%add w a64) 0 MAP-ENTRY -1))
      (else (maps-patch! g (%add w a64) 0 0 -1)))))
