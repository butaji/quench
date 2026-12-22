;; facts.qc: the one analysis engine's walk and solver over a KQ term. (facts-init TERM ROOM) sizes the
;; node tables; (lab TERM 0) labels TERM: names become binder ids, every lambda, if, op and call gets an
;; id, and the tables say what each id is. An analysis is its lattice and transfer rules over these
;; tables (bta.qc: binding times; slow.qc: the slow-code rules), solved by one worklist: a unit (a
;; lambda label, or 0 for the root) reruns when an id it read with rd changes and enq-all wakes it.
;; (fold-nodes NODE F ACC) walks a labeled term without entering a lambda's body: a lambda's body is a unit
;; of its own.
;;
;; INFO[l] = (PARAM-IDS BODY FREE-IDS) of lambda l; ENCL[id] its enclosing lambda; INITN[id] the term a
;; let binds to id; NAMEOF[id] a binder's (or a let-bound lambda's) name; LINE[id] the source line of a
;; node labeled inside (%line N T) (0 when unknown); FREES the (name . id) of the free names; GROUPS the
;; labeled let groups (T nodes), most recent first.
(define NID 0)
(define (new-id) (begin (set! NID (%add NID 1)) (%store LINE NID CURLINE) NID))
(define INITN 0) (define INFO 0) (define ENCL 0) (define NAMEOF 0) (define LINE 0) (define CURLINE 0)
(define FREES (quote ()))
(define DEPS 0) (define INQ 0) (define Q (quote ())) (define CUR 0) (define SEENRD 0) (define RUN 0) (define MARK 0) (define STAMP 0)
(define SCOPE 0) (define GROUPS (quote ()))
(define (tsize t) (if (%eq? (%kind t) (quote list)) (%add (tsize (%car t)) (tsize (%cdr t))) 1))
(define (arr n v) (fill-arr (%alloc n) 0 n v))
(define (fill-arr b i n v) (if (%lt i n) (begin (%store b i v) (fill-arr b (%add i 1) n v)) b))
(define (pow2-above n k) (if (%lt n k) k (pow2-above n (%mul k 2))))
(define (facts-init n)
  (begin (set! NID 0) (set! FREES (quote ())) (set! CURLINE 0) (set! RUN 0) (set! STAMP 0) (set! Q (quote ())) (set! GROUPS (quote ()))
         (set! INITN (arr n 0)) (set! INFO (arr n 0)) (set! ENCL (arr n 0)) (set! NAMEOF (arr n 0)) (set! LINE (arr n 0))
         (set! DEPS (arr n (quote ()))) (set! INQ (arr n 0)) (set! SEENRD (arr n 0)) (set! MARK (arr n 0))
         (set! SCOPE (arr (pow2-above n 8) (quote ())))))

; ---- the worklist ----
(define (enq u) (if (%eq (%load INQ u) 1) 0 (begin (%store INQ u 1) (set! Q (%cons u Q)))))
(define (enq-all us) (if (%null? us) 0 (begin (enq (%car us)) (enq-all (%cdr us)))))
; arr[id], read by the current unit (which reruns when it changes; a unit may be listed twice, enq
; ignores the second)
(define (rd arr id) (begin (if (%eq (%load SEENRD id) RUN) 0 (begin (%store SEENRD id RUN) (%store DEPS id (%cons CUR (%load DEPS id))))) (%load arr id)))
;; runs the queued units with run (INQ[u]: 0 never queued, 1 queued, 2 done) until none is left
(define (drain-with run)
  (if (%null? Q) 0
      (let ((u (%car Q))) (begin (set! Q (%cdr Q)) (%store INQ u 2) (set! CUR u) (set! RUN (%add RUN 1)) (run u) (drain-with run)))))

; ---- scope: a hashed table of name -> the stack of its binder ids, innermost first ----
(define (scope-of x)
  (let ((i (%and (%hash x) (%sub (%len SCOPE) 1))))
    (let ((hit (assoc-name x (%load SCOPE i))))
      (if hit (%cdr hit) (let ((b (arr 1 (quote ())))) (begin (%store SCOPE i (%cons (%cons x b) (%load SCOPE i))) b))))))
(define (resolve x)
  (let ((s (%load (scope-of x) 0)))
    (if (%null? s)
        (let ((f (assoc-name x FREES)))
          (if f (%cdr f) (let ((i (new-id))) (begin (set! FREES (%cons (%cons x i) FREES)) i))))
        (%car s))))
; binds xs to ids for (body): the first of two equal names wins
(define (scoped xs ids body)
  (begin (push-names (rev-of xs) (rev-of ids))
         (let ((r (body))) (begin (map (fn (x) (let ((b (scope-of x))) (%store b 0 (%cdr (%load b 0))))) xs) r))))
(define (push-names xs ids)
  (if (%null? xs) 0
      (let ((b (scope-of (%car xs)))) (begin (%store NAMEOF (%car ids) (%car xs)) (%store b 0 (%cons (%car ids) (%load b 0))) (push-names (%cdr xs) (%cdr ids))))))
(define (rev-of xs) (let go ((xs xs) (acc (quote ()))) (if (%null? xs) acc (go (%cdr xs) (%cons (%car xs) acc)))))

; ---- labeling ----
(define (lab t encl)
  (cond ((%eq? (%kind t) (quote sym))
         (if (if (%eq? t (quote #t)) 1 (%eq? t (quote #f))) (list (quote K) t) (list (quote V) (resolve t))))
        ((%eq? (%kind t) (quote list)) (lab-list t encl))
        (else (list (quote K) t))))
(define (encl-id e) (let ((i (new-id))) (begin (%store ENCL i e) i)))
(define (lab-all ts encl) (map (fn (t) (lab t encl)) ts))
(define (lab-list t encl)
  (let ((h (%car t)))
    (cond ((%eq? h (quote quote)) (list (quote K) (nth t 1)))
          ((%eq? h (quote %line)) (let ((saved CURLINE)) (begin (set! CURLINE (nth t 1)) (let ((r (lab (nth t 2) encl))) (begin (set! CURLINE saved) r)))))
          ((%eq? h (quote fn))
           (let ((l (new-id)) (ps (nth t 1)))
             (let ((ids (map (fn (p) (new-id)) ps)))
               (let ((body (scoped ps ids (fn () (lab (nth t 2) l)))))
                 (let ((fvs (free-ids body ids)))
                   (begin (%store INFO l (list ids body fvs)) (%store ENCL l encl) (list (quote L) l ids body fvs)))))))
          ((%eq? h (quote let))
           (let ((xs (map (fn (b) (%car b)) (nth t 1))))
             (let ((ids (map (fn (x) (new-id)) xs)))
               (let ((g (scoped xs ids (fn ()
                          (list (quote T) (map (fn (b) (let ((id (resolve (%car b))) (e (lab (nth b 1) encl))) (begin (%store INITN id e) (if (%eq? (%car e) (quote L)) (%store NAMEOF (nth e 1) (%car b)) 0) (list id e)))) (nth t 1)) (lab (nth t 2) encl))))))
                 (begin (set! GROUPS (%cons g GROUPS)) g)))))
          ((%eq? h (quote if)) (list (quote I) (encl-id encl) (lab (nth t 1) encl) (lab (nth t 2) encl) (lab (nth t 3) encl)))
          ((%eq? h (quote reset)) (list (quote R) (lab (nth t 1) encl)))
          ((%eq? h (quote shift)) (let ((k (new-id))) (list (quote H) k (scoped (list (nth t 1)) (list k) (fn () (lab (nth t 2) encl))))))
          ((op-head? h) (list (quote O) h (encl-id encl) (lab-all (%cdr t) encl)))
          (else (let ((c (new-id))) (begin (%store ENCL c encl) (list (quote A) c (lab h encl) (lab-all (%cdr t) encl))))))))
; the ids a labeled term references and does not bind, less own
; (MARK[id] = STAMP: bound here or already listed)
(define (free-ids t own)
  (let ((acc (refs t (%cons (quote ()) (quote ())))))
    (begin (set! STAMP (%add STAMP 1)) (mark-all own) (mark-all (%cdr acc)) (unmarked (%car acc)))))
(define (mark-all xs) (if (%null? xs) 0 (begin (%store MARK (%car xs) STAMP) (mark-all (%cdr xs)))))
(define (unmarked xs)
  (if (%null? xs) (quote ())
      (if (%eq (%load MARK (%car xs)) STAMP) (unmarked (%cdr xs)) (begin (%store MARK (%car xs) STAMP) (%cons (%car xs) (unmarked (%cdr xs)))))))
(define (refs t acc)
  (let ((h (%car t)))
    (cond ((%eq? h (quote K)) acc)
          ((%eq? h (quote V)) (%cons (%cons (nth t 1) (%car acc)) (%cdr acc)))
          ((%eq? h (quote L)) (let ((a (refs (nth t 3) acc))) (%cons (%car a) (app (nth t 2) (%cdr a)))))
          ((%eq? h (quote T)) (refs (nth t 2) (refs-binds (nth t 1) acc)))
          ((%eq? h (quote I)) (refs (nth t 4) (refs (nth t 3) (refs (nth t 2) acc))))
          ((%eq? h (quote R)) (refs (nth t 1) acc))
          ((%eq? h (quote H)) (let ((a (refs (nth t 2) acc))) (%cons (%car a) (%cons (nth t 1) (%cdr a)))))
          ((%eq? h (quote O)) (refs-list (nth t 3) acc))
          (else (refs-list (nth t 3) (refs (nth t 2) acc))))))
(define (refs-list ts acc) (if (%null? ts) acc (refs-list (%cdr ts) (refs (%car ts) acc))))
(define (refs-binds bs acc) (if (%null? bs) acc (refs-binds (%cdr bs) (let ((a (refs (nth (%car bs) 1) acc))) (%cons (%car a) (%cons (%car (%car bs)) (%cdr a)))))))

; ---- the walk: (fold-nodes NODE F ACC) calls (F ACC N) on each node N of the labeled NODE in preorder: the
; calls and ops' arguments, the if's parts, a let's values and body, reset and shift's bodies. A lambda is
; seen (its N is an L) but not entered.
(define (fold-nodes t f acc)
  (let* ((acc1 (f acc t)) (h (%car t)))
    (cond ((%eq? h (quote A)) (fold-all (nth t 3) f (fold-nodes (nth t 2) f acc1)))
          ((%eq? h (quote O)) (fold-all (nth t 3) f acc1))
          ((%eq? h (quote I)) (fold-nodes (nth t 4) f (fold-nodes (nth t 3) f (fold-nodes (nth t 2) f acc1))))
          ((%eq? h (quote T)) (fold-nodes (nth t 2) f (fold-binds (nth t 1) f acc1)))
          ((%eq? h (quote R)) (fold-nodes (nth t 1) f acc1))
          ((%eq? h (quote H)) (fold-nodes (nth t 2) f acc1))
          (else acc1))))
(define (fold-all ts f acc) (if (%null? ts) acc (fold-all (%cdr ts) f (fold-nodes (%car ts) f acc))))
(define (fold-binds bs f acc) (if (%null? bs) acc (fold-binds (%cdr bs) f (fold-nodes (nth (%car bs) 1) f acc))))
