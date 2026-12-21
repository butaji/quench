; lang.qc: the core Lua and JS are both written on, in surface QC (expanded by surface.qc). A language
; file is loaded after it and defines the rows where the two differ:
;   (truthy? v)            v's truth value
;   (text-sym? v)          whether a symbol that is not a boolean is a string
;   (tostr v)              v's text
;   (binop op)             the function of two values for an operator symbol, or #f
;   (call f this args)     calls the function value f with this and the list args
;   (cx-global name)       the closure reading a name in no scope; (set-global name v) writes one
; Everything else is shared: lists, values, text, scopes and env boxes, the signals of a statement, and
; the skeleton of expressions, branches, loops, calls and function literals.
; A function literal's frame holds its names (the this slot first when lead), then its locals, unset.

(define NORMAL (quote normal)) (define BREAK (quote break)) (define CONT (quote continue)) (define RET (quote return))
(define NL (%symbytes (quote (10)))) (define EMPTY (%symbytes (quote ())))
; the separators are fns: a library fn reached through a language's closures must not name a non-fn binding
(define (tab-text) (%symbytes (quote (9)))) (define (space-text) (%symbytes (quote (32))))

; ---- lists and nodes ----
(define (first xs) (if (%null? xs) (quote ()) (%car xs)))
(define (rest-of xs) (if (%null? xs) xs (%cdr xs)))
(define (kid e i) (if (%eq? i 0) (%car e) (kid (%cdr e) (%sub i 1))))
(define (list1 v) (%cons v (quote ())))
(define (box v) (let ((b (%alloc 1))) (%store b 0 v) b))
(define (mem? x xs) (if (%null? xs) #f (if (%eq? x (%car xs)) #t (mem? x (%cdr xs)))))
(define (bool c) (if c #t #f))

; ---- objects and tables: word 0 is the entries, a list of 2-word blocks [key value]. Past 8 entries a Lua
; table moves them to word 4, a hash index [count, bucket 1 .. bucket B] (B a power of 2, each bucket a list).
; Sizes are literals (a top-level number define reads as nil here). A JS object's word 4 is an int: no index.
(define (entry es k)
  (if (%null? es) (quote ()) (if (%eq? (%load (%car es) 0) k) (%car es) (entry (%cdr es) k))))
(define (index? o) (%eq? (%kind (%load o 4)) (quote ptr)))
(define (more? xs n) (if (%null? xs) #f (if (%lt n 1) #t (more? (%cdr xs) (%sub n 1)))))
(define (bucket-of ix k) (%add 1 (%and (%hash k) (%sub (%len ix) 2))))
(define (find o k)
  (let ((ix (%load o 4)))
    (if (%eq? (%kind ix) (quote ptr)) (entry (%load ix (bucket-of ix k)) k) (entry (%load o 0) k))))
(define (get-own o k) (let ((e (find o k))) (if (%null? e) (quote ()) (%load e 1))))
(define (set-own o k v)
  (let ((e (find o k)))
    (if (%null? e) (add-own o k v) (%store e 1 v))))
(define (add-own o k v)
  (let ((n (%alloc 2)))
    (%store n 0 k) (%store n 1 v)
    (cond ((index? o) (index-add o n))
          ((if (%null? (%load o 4)) (more? (%load o 0) 8) #f)
           (begin (%store o 4 (index-put (relink (%load o 0) (new-index 16)) n)) (%store o 0 (quote ()))))
          (else (%store o 0 (%cons n (%load o 0)))))))
(define (new-index b) (fill-nil (%alloc (%add b 1)) 1))
(define (fill-nil ix i) (if (%lt i (%len ix)) (begin (%store ix i (quote ())) (fill-nil ix (%add i 1))) ix))
(define (index-put ix n)
  (let ((b (bucket-of ix (%load n 0)))) (%store ix 0 (%add 1 (%load ix 0))) (%store ix b (%cons n (%load ix b))) ix))
(define (relink es ix) (if (%null? es) ix (relink (%cdr es) (index-put ix (%car es)))))
(define (relink-buckets old ix i) (if (%lt i (%len old)) (relink-buckets old (relink (%load old i) ix) (%add i 1)) ix))
; n joins o's index; a full index first doubles its buckets
(define (index-add o n)
  (let ((ix (%load o 4)))
    (%store o 4 (index-put (if (%lt (%sub (%len ix) 1) (%add 1 (%load ix 0))) (relink-buckets ix (new-index (%mul 2 (%sub (%len ix) 1))) 1) ix) n))))

; ---- values ----
(define (int? v) (%eq? (%kind v) (quote int)))
(define (ints? a b) (if (%eq? (%kind a) (quote int)) (%eq? (%kind b) (quote int)) #f))
(define (flt? v) (%eq? (%kind v) (quote float)))
(define (num? v) (if (int? v) #t (flt? v)))
(define (str? v)
  (if (%eq? (%kind v) (quote sym)) (if (%eq? v #t) #f (if (%eq? v #f) #f (text-sym? v))) #f))
(define (tofloat v) (if (int? v) (%i2f v) v))

; ---- text: codes of ints, string length and order, and the text of a list of values ----
(define (digit-codes n acc)
  (let ((acc2 (%cons (%add 48 (%rem n 10)) acc)))
    (if (%lt n 10) acc2 (digit-codes (%div n 10) acc2))))
; the digits of a negative n, taken negative so that the least integer has them too
(define (neg-digit-codes n acc)
  (let ((acc2 (%cons (%sub 48 (%rem n 10)) acc)))
    (if (%lt n -9) (neg-digit-codes (%div n 10) acc2) acc2)))
(define (int-codes n)
  (if (%lt n 0) (%cons 45 (neg-digit-codes n (quote ()))) (digit-codes n (quote ()))))
(define (slen s i) (if (%lt (%symbyte s i) 0) i (slen s (%add i 1))))
(define (str-lt a b i)
  (let ((x (%symbyte a i)) (y (%symbyte b i)))
    (if (%lt y 0) #f
        (if (%lt x 0) #t
            (if (%eq? x y) (str-lt a b (%add i 1)) (bool (%lt x y)))))))
(define (join-text sep xs)
  (if (%null? xs) EMPTY
      (if (%null? (%cdr xs)) (tostr (%car xs))
          (%symcat (%symcat (tostr (%car xs)) sep) (join-text sep (%cdr xs))))))

; ---- scopes: the names bound at a point, innermost first, in the order of the env there ----
(define (bind-sc names sc) (if (%null? names) sc (bind-sc (%cdr names) (%cons (%car names) sc))))
(define (slot-of name sc)
  (if (%null? sc) -1
      (if (%eq? (%car sc) name) 0 (let ((i (slot-of name (%cdr sc)))) (if (%lt i 0) i (%add i 1))))))
(define (env-box env i) (if (%eq? i 0) (%car env) (env-box (%cdr env) (%sub i 1))))
; a function's vararg name VA is its last name: it takes the values left over
(define VA (quote vararg-list))
(define (snoc xs x) (if (%null? xs) (list1 x) (%cons (%car xs) (snoc (%cdr xs) x))))
(define (push-vals names vals env)
  (cond ((%null? names) env)
        ((%eq? (%car names) VA) (%cons (box vals) env))
        ((%null? vals) (push-vals (%cdr names) vals (%cons (box (quote ())) env)))
        (else (push-vals (%cdr names) (%cdr vals) (%cons (box (%car vals)) env)))))

; ---- expressions: each compiles to (fn (env) value); a list of values to (fn (env) list) ----
(define (cx-const v) (fn (env) v))
(define (cx-var name sc)
  (let ((i (slot-of name sc)))
    (cond ((%lt i 0) (cx-global name))
          ((%eq? i 0) (fn (env) (%load (%car env) 0)))
          ((%eq? i 1) (fn (env) (%load (%car (%cdr env)) 0)))
          ((%eq? i 2) (fn (env) (%load (%car (%cdr (%cdr env))) 0)))
          (else (fn (env) (%load (env-box env i) 0))))))
; the writer of a name: (fn (env v))
(define (cx-set name sc)
  (let ((i (slot-of name sc)))
    (if (%lt i 0) (fn (env v) (set-global name v)) (fn (env v) (%store (env-box env i) 0 v)))))
(define (cx-one e sc) (let ((h (cx e sc))) (fn (env) (list1 (h env)))))
; the values of es, the last one compiled by last (a list of values each)
(define (cx-list es sc last)
  (cond ((%null? es) (fn (env) (quote ())))
        ((%null? (%cdr es)) (last (%car es) sc))
        (else (let ((h (cx (%car es) sc)) (t (cx-list (%cdr es) sc last)))
                (fn (env) (let ((v (h env))) (%cons v (t env))))))))
(define (cx-apply f as) (fn (env) (let ((fv (f env))) (call fv (quote ()) (as env)))))
(define (cx-bin f a b) (fn (env) (let ((x (a env))) (f x (b env)))))
(define (cx-and a b) (fn (env) (let ((x (a env))) (if (truthy? x) (b env) x))))
(define (cx-or a b) (fn (env) (let ((x (a env))) (if (truthy? x) x (b env)))))
(define (cx-branch c a b) (fn (env) (if (truthy? (c env)) (a env) (b env))))
; a function literal: its frame holds the names (lead: the call's this first) and the locals, unset
(define (cx-fn lead names locals run)
  (fn (env) (fn (this args)
    (let ((r (run (push-vals locals (quote ()) (push-vals names (if lead (%cons this args) args) env)))))
      (if (if (%eq? (%kind r) (quote list)) (%eq? (%car r) RET) #f) (%cdr r) (quote ()))))))

; ---- statements: (fn (env) signal); a signal is normal, break, continue, or (return . values) ----
(define (cs-seq run rest) (fn (env) (let ((r (run env))) (if (%eq? r NORMAL) (rest env) r))))
(define (go-on? r) (if (%eq? r NORMAL) #t (%eq? r CONT)))
(define (loop-while c b env)
  (if (truthy? (c env))
      (let ((r (b env))) (if (go-on? r) (loop-while c b env) (if (%eq? r BREAK) NORMAL r)))
      NORMAL))
