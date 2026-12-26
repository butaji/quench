;; In a function of very many blocks, a value that is read far from where it is made lives in a slot of its own, and no
;; block between speaks of it.
;; Far is counted in usual blocks for a value that a usual block makes: rare blocks between, and a rare reader, do not
;; send it to memory.
;; Which of these homes are live is worked out as for any other value: a row of bits for each block has those that some
;; way from the block's start reads before it makes them.
;; So a map names no home that nothing reads any more, homes that are never live together share a slot, and only one
;; that is live at the function's start has to be emptied there.
(define MANY-BLOCKS 512)
(define FAR-BLOCKS 64)
(define FAR-USUAL 1024)
(define HOME-UP 5)
(define HOME-LOW 31)
(define (home? g x) (-> (Gx Ins) truth) (if (none? x) #f (if (homed? x) (not (made-again? g x)) #f)))
(define (homes! g f) (-> (Gx Fn) int)
  (changes f g)
  (if (%lt (order-len f) MANY-BLOCKS)
    0
    (let ((far (usual-before f)))
      (begin
        (each-ordered
          (fn (b)
            (begin
              (%store b B-NEED #t)
              (each (fn (p) (begin (%store p I-BEFORE (%load b B-AT)) 0)) (%load b B-PARAMS))
              (each (fn (v) (begin (%store v I-BEFORE (%load b B-AT)) 0)) (%load b B-BODY))))
          f)
        (each-ordered
          (fn (b)
            (begin
              (each (fn (v) (if (folded? v) 0 (each-read (fn (x) (home-of! g far x (%load b B-AT))) g v)))
                (%load b B-BODY))
              (each (fn (e) (homes-of! g far (edge-args e) (%load b B-AT))) (%load b B-SUCC))))
          f)
        (let ((late
                (fold-int
                  (fn (k vs)
                    (let ((b (order-at f k))) (homes-onto g (%load b B-BODY) (homes-onto g (%load b B-PARAMS) vs))))
                  (quote ()) 0 (order-len f))))
          (if (pair? late) (homes-live! g f late (len late)) 0))))))
(define (homes-onto g xs vs) (-> (Gx (seq Ins) (seq Ins)) (seq Ins))
  (fold (fn (x vs) (if (home? g x) (%cons x vs) vs)) vs xs))
(define (far-apart? usual at made k) (-> (int int int int) truth)
  (cond
    ((%lt usual 0) (%lt FAR-BLOCKS (magnitude (%sub k made))))
    ((%lt at 0) #f)
    (else (%lt FAR-USUAL (magnitude (%sub at usual))))))
(define (homes-of! g far xs k) (-> (Gx Ints64 (seq Ins) int) int) (changes xs) (each (fn (x) (home-of! g far x k)) xs))
(define (usual-before f) (-> (Fn) Ints64) (let ((far (arr (order-len f) 0))) (begin (usual-from! f far 0 0) far)))
(define (usual-from! f far k got) (-> (Fn Ints64 int int) int)
  (changes far)
  (cond
    ((%le (order-len f) k) 0)
    ((%load (order-at f k) B-COLD) (begin (%store far k (%sub -1 got)) (usual-from! f far (%add k 1) got)))
    (else (begin (%store far k got) (usual-from! f far (%add k 1) (%add got 1))))))
(define (home-of! g far x k) (-> (Gx Ints64 Ins int) int)
  (changes x)
  (if
    (if (none? x)
      #f
      (if (made-again? g x)
        #t
        (if (far-apart? (%load far (%load x I-BEFORE)) (%load far k) (%load x I-BEFORE) k)
          (%le (%load x I-KIND) HELD-REF)
          #f)))
    (begin (%store x I-SPOT HOMED) 0)
    0))
;; LATE has the homes from the last block that makes one to the first.
(define (homes-live! g f late n) (-> (Gx Fn (seq Ins) int) int)
  (changes g f late)
  (let* ((wide (%add (%shr (%sub n 1) HOME-UP) 1))
         (h (Homes (arr n (no-ins f)) (arr (%load f F-IDS) -1) (arr (%mul (order-len f) wide) 0) wide)))
    (begin
      (homes-numbered! h late 0)
      (%store g G-HOMES h)
      (each-ordered
        (fn (b)
          (let ((k (%load b B-AT)))
            (begin
              (each (fn (v) (if (folded? v) 0 (each-read (fn (x) (home-read! g h x k)) g v))) (%load b B-BODY))
              (each (fn (e) (homes-given g (%load (edge-to e) B-PARAMS) (edge-args e) (fn (x) (home-read! g h x k))))
                (%load b B-SUCC)))))
        f)
      (home-rounds! h f late)
      (each-home h 0
        (fn (v) (begin (%store v I-SLOT (g-num g GN-HOMES)) (g-num! g GN-HOMES (%add (g-num g GN-HOMES) 1)))))
      (g-num! g GN-SLOTS (g-num g GN-HOMES))
      (home-slots! g h (rev late) (arr (%add n 1) -1)))))
(define (homes-numbered! h vs n) (-> (Homes (seq Ins) int) int)
  (changes h)
  (if (pair? vs)
    (begin
      (%store (%load h H-OF) n (%car vs))
      (%store (%load h H-AT) (%load (%car vs) I-N) n)
      (homes-numbered! h (%cdr vs) (%add n 1)))
    0))
(define (home-number h x) (-> (Homes Ins) int)
  (let ((n (%load (%load h H-AT) (%load x I-N)))) (if (%lt n 0) (fail (quote home-that-nothing-makes)) n)))
(define (homes-given g ps xs go)
  (if (if (pair? ps) (pair? xs) #f)
    (begin
      (if (if (%lt 0 (%load (%car ps) I-USES)) (home? g (%car xs)) #f) (go (%car xs)) 0)
      (homes-given g (%cdr ps) (%cdr xs) go))
    0))
(define (home-read! g h x k) (-> (Gx Homes Ins int) int)
  (changes h)
  (if (if (home? g x) (not (%eq (%load x I-BEFORE) k)) #f)
    (let* ((n (home-number h x)) (at (%add (%mul k (%load h H-WIDE)) (%shr n HOME-UP))))
      (begin (%store (%load h H-LIVE) at (%or (%load (%load h H-LIVE) at) (%shl 1 (%and n HOME-LOW)))) 0))
    0))
(define (row-word h k w) (-> (Homes int int) int) (%load (%load h H-LIVE) (%add (%mul k (%load h H-WIDE)) w)))
(define (home-in? g k v) (-> (Gx int Ins) truth)
  (let* ((h (%load g G-HOMES)) (n (home-number h v)))
    (%eq (%and (%shr (row-word h k (%shr n HOME-UP)) (%and n HOME-LOW)) 1) 1)))
(define (out-word h b w) (-> (Homes Blk int) int)
  (fold (fn (e bits) (%or bits (row-word h (%load (edge-to e) B-AT) w))) 0 (%load b B-SUCC)))
(define (print-made-before vs k) (-> ((seq Ins) int) (seq Ins))
  (if (pair? vs)
    (if (%eq (%load (%car vs) I-BEFORE) k) (%cons (%car vs) (print-made-before (%cdr vs) k)) (quote ()))
    (quote ())))
(define (made-bits h vs w) (-> (Homes (seq Ins) int) int)
  (fold
    (fn (v bits) (let ((n (home-number h v))) (if (%eq (%shr n HOME-UP) w) (%or bits (%shl 1 (%and n HOME-LOW))) bits)))
    0 vs))
(define (home-rounds! h f late) (-> (Homes Fn (seq Ins)) int)
  (changes h)
  (if (home-round! h f (%sub (order-len f) 1) late #f) (home-rounds! h f late) 0))
(define (home-round! h f k vs changed) (-> (Homes Fn int (seq Ins) bool) bool)
  (changes h)
  (if (%lt k 0)
    changed
    (let ((made (print-made-before vs k)))
      (home-round! h f (%sub k 1) (drop vs (len made)) (row-grown! h (order-at f k) k made 0 changed)))))
(define (row-grown! h b k made w changed) (-> (Homes Blk int (seq Ins) int bool) bool)
  (changes h)
  (if (%lt w (%load h H-WIDE))
    (let* ((was (row-word h k w))
           (out (out-word h b w))
           (now (if (%eq out 0) was (%or was (%and out (%xor (made-bits h made w) -1))))))
      (row-grown! h b k made (%add w 1)
        (if (%eq was now) changed (begin (%store (%load h H-LIVE) (%add (%mul k (%load h H-WIDE)) w) now) #t))))
    changed))
(define (each-bit h bits n go)
  (if (%eq bits 0)
    0
    (begin (if (%eq (%and bits 1) 0) 0 (go (%load (%load h H-OF) n))) (each-bit h (%shr bits 1) (%add n 1) go))))
(define (each-home h k go) (each-int (fn (w) (each-bit h (row-word h k w) (%shl w HOME-UP) go)) 0 (%load h H-WIDE)))
;; The homes that are read after block B.
(define (each-home-out g b go)
  (let ((h (%load g G-HOMES)))
    (if (%eq (%load h H-WIDE) 0)
      0
      (begin
        (each-int (fn (w) (each-bit h (out-word h b w) (%shl w HOME-UP) go)) 0 (%load h H-WIDE))
        (each (fn (e) (homes-given g (%load (edge-to e) B-PARAMS) (edge-args e) go)) (%load b B-SUCC))))))
;; Where one of two homes that are live together is made, the other is live: so a slot is free for a home if none has it
;; that is live or made in its block.
;; One that is live at the function's start, where nothing has made it, shares its slot with none.
(define (home-slots! g h vs seen) (-> (Gx Homes (seq Ins) Ints64) int)
  (changes g vs)
  (fills seen)
  (if (pair? vs)
    (let* ((k (%load (%car vs) I-BEFORE)) (made (print-made-before vs k)))
      (begin
        (each-home h k
          (fn (v)
            (let ((s (%load v I-SLOT)))
              (if (%lt s 0) (fail (quote home-read-before-it-is-made)) (begin (%store seen s k) 0)))))
        (each
          (fn (v)
            (if (%le 0 (%load v I-SLOT))
              0
              (let ((s (slot-unseen seen (g-num g GN-HOMES) k)))
                (begin
                  (%store seen s k)
                  (%store v I-SLOT s)
                  (g-num! g GN-SLOTS (max-int (g-num g GN-SLOTS) (%add s 1)))))))
          made)
        (home-slots! g h (drop vs (len made)) seen)))
    0))
(define (slot-unseen seen s k) (-> (Ints64 int int) int) (if (%eq (%load seen s) k) (slot-unseen seen (%add s 1) k) s))
;; What is read of a home after block B: this is asked for the homes B makes, and for all that are live in it if it can
;; collect.
(define (home-out? g b v) (-> (Gx Blk Ins) truth)
  (let* ((h (%load g G-HOMES)) (n (home-number h v)))
    (if (%eq (%and (%shr (out-word h b (%shr n HOME-UP)) (%and n HOME-LOW)) 1) 1)
      #t
      (any? (fn (e) (home-given? (%load (edge-to e) B-PARAMS) (edge-args e) v)) (%load b B-SUCC)))))
(define (home-given? ps xs v) (-> ((seq Ins) (seq Ins) Ins) truth)
  (if (if (pair? ps) (pair? xs) #f)
    (if (if (%lt 0 (%load (%car ps) I-USES)) (%eq? (%car xs) v) #f) #t (home-given? (%cdr ps) (%cdr xs) v))
    #f))
(define (may-collect? g b) (-> (Gx Blk) truth) (any? (fn (v) (collects? (%load g G-CALM) v)) (%load b B-BODY)))
(define (homes-next! g b next) (-> (Gx Blk (seq int)) int)
  (changes g b)
  (if (%eq (%load (%load g G-HOMES) H-WIDE) 0)
    0
    (let ((made (fn (v) (if (home? g v) (if (home-out? g b v) (begin (%store v I-NEXT next) 0) 0) 0))))
      (if (may-collect? g b)
        (each-home-out g b (fn (v) (begin (%store v I-NEXT next) 0)))
        (begin (each made (%load b B-PARAMS)) (each made (%load b B-BODY)))))))
(define (homes-passed! g b) (-> (Gx Blk) int)
  (changes g b)
  (if (%eq (%load (%load g G-HOMES) H-WIDE) 0)
    0
    (let ((none (fn (v) (begin (if (home? g v) (%store v I-NEXT (quote ())) (quote ())) 0))))
      (begin
        (if (may-collect? g b) (begin (each-home-out g b none) (each-home (%load g G-HOMES) (%load b B-AT) none)) 0)
        (each none (%load b B-PARAMS))
        (each (fn (v) (begin (none v) (if (folded? v) 0 (each-read none g v)))) (%load b B-BODY))))))
(define (homes-held! g b) (-> (Gx Blk) int)
  (changes g)
  (if (if (%lt 0 (%load (%load g G-HOMES) H-WIDE)) (may-collect? g b) #f)
    (each-home (%load g G-HOMES) (%load b B-AT)
      (fn (v) (if (holds? v) (begin (%store g G-HELD (%cons v (%load g G-HELD))) 0) 0)))
    0))
