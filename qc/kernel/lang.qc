; lang.qc: the core that Lua and JS are both written on, in surface QC. A language file defines the rows where
; they differ: (truthy? v), (text-sym? v), (tostr v), (binop op), (call f this args), (cx-global name) and
; (set-global name v). A function literal's frame holds its names (this first when lead), then its locals.

(define NORMAL (quote normal)) (define BREAK (quote break)) (define CONT (quote continue)) (define RET (quote return))
(define NL (%symbytes (quote (10)))) (define EMPTY (%symbytes (quote ())))
; the separators are fns: a library fn reached through a language's closures must not name a non-fn binding
(define (tab-text) (%symbytes (quote (9)))) (define (space-text) (%symbytes (quote (32))))

; ---- lists and nodes ----
(define (first xs) (if (%null? xs) (quote ()) (%car xs)))
(define (kid e i) (if (%eq? i 0) (%car e) (kid (%cdr e) (%sub i 1))))
(define (list1 v) (%cons v (quote ())))
(define (list3 a b c) (%cons a (%cons b (list1 c))))
(define (nth xs i) (if (%null? xs) (quote ()) (if (%eq? i 0) (%car xs) (nth (%cdr xs) (%sub i 1)))))
(define (drop xs n) (if (%null? xs) xs (if (%eq? n 0) xs (drop (%cdr xs) (%sub n 1)))))
(define (take xs n) (if (%eq? n 0) (quote ()) (%cons (%car xs) (take (%cdr xs) (%sub n 1)))))
(define (box v) (let ((b (%alloc 1))) (%store b 0 v) b))
(define (bool c) (if c #t #f))

; ---- exceptions: (raise v) shifts to the nearest reset, whose result is (THROWN . v). (guarded thunk) runs
; thunk under a reset: (OK . value), or (THROWN . v) when it raised. JS throws and Lua errors are both raises.
(define THROWN (quote error)) (define OK (quote ok))
(define (raise v) (shift k (%cons THROWN v)))
(define (guarded thunk) (reset (%cons OK (thunk))))

; ---- objects and tables (the words are in layout.qc): word T-SHAPE is the object's shape (qc/kernel/shape.qc)
; and word T-SLOTS its named values. While the shape is not DICT the values sit in a block by slot, and a
; new string key is a shape transition. Any other key, or one past SHAPE-MAX, makes the object a dictionary:
; its shape becomes DICT and word T-SLOTS a hash body [count, key 1, value 1 .. key C, value C] of C slots
; (C a power of 2), open-addressed by %hash, or () while it has none. A key is never removed, in either
; mode: a nil value marks a dead key, so a probe still passes it. A body keeps a quarter of its slots free
; (a body of 2 may be full, and a probe gives up after C slots); a fuller one doubles, keeping its live slots.
(define (dict? o) (%eq? (%load o T-SHAPE) DICT))
(define (get-own o k)
  (if (dict? o) (body-get o k)
      (let ((i (shape-slot (%load o T-SHAPE) k))) (if (%lt i 0) (quote ()) (%load (%load o T-SLOTS) i)))))
(define (set-own o k v)
  (if (dict? o) (body-set o k v)
      (let ((i (shape-slot (%load o T-SHAPE) k)))
        (if (%lt i 0) (shape-put o k v) (%store (%load o T-SLOTS) i v)))))
; the position of k among o's own entries (its slot), or -1
(define (own-pos o k)
  (if (dict? o) (let ((w (vslot o k))) (if (%lt w 0) -1 (%sub (%div w 2) 1))) (shape-slot (%load o T-SHAPE) k)))
; the first own entry with a value at position j or after, as the list (key value), or ()
(define (own-from o j)
  (if (dict? o) (body-from (%load o T-SLOTS) j) (slots-from (%load o T-SHAPE) (%load o T-SLOTS) j)))
(define (body-from b j)
  (if (if (%null? b) #t (%le (cap b) j)) (quote ())
      (let ((v (%load b (%add 2 (%mul 2 j))))) (if (%null? v) (body-from b (%add j 1)) (%cons (key-at b j) (list1 v))))))
(define (slots-from s b j)
  (if (%le (shape-count s) j) (quote ())
      (let ((v (%load b j))) (if (%null? v) (slots-from s b (%add j 1)) (%cons (shape-key s j) (list1 v))))))
; the key in slot j of shape s
(define (shape-key s j) (if (%eq (%load s 2) j) (%load s 1) (shape-key (%load s 0) j)))
(define (shape-put o k v)
  (let* ((s (%load o T-SHAPE))
         (t (if (if (%lt (shape-count s) SHAPE-MAX) (%eq? (%kind k) (quote sym)) #f) (shape-add s k 0) (quote ()))))
    (if (%null? t) (begin (to-dict o) (body-set o k v))
        (begin (%store (slots-room o (shape-count s)) (shape-count s) v) (%store o T-SHAPE t)))))
; o's value block with room for slot n
(define (slots-room o n)
  (let ((b (%load o T-SLOTS)))
    (if (if (%null? b) #f (%lt n (%len b))) b
        (let ((nb (%alloc (if (%null? b) SLOTS-MIN (%mul 2 (%len b))))))
          (begin (copy-words b nb 0 n) (%store o T-SLOTS nb) nb)))))
(define (copy-words from to i n) (if (%lt i n) (begin (%store to i (%load from i)) (copy-words from to (%add i 1) n)) 0))
(define (to-dict o)
  (let ((ks (shape-keys (%load o T-SHAPE))) (b (%load o T-SLOTS)))
    (begin (%store o T-SHAPE DICT) (%store o T-SLOTS (quote ())) (dict-fill o ks b 0))))
(define (dict-fill o ks b i)
  (if (%null? ks) 0 (begin (body-set o (%car ks) (%load b i)) (dict-fill o (%cdr ks) b (%add i 1)))))
(define (cap b) (%div (%sub (%len b) 1) 2))
(define (key-at b i) (%load b (%add 1 (%mul 2 i))))
(define (probe b k i n)
  (cond ((%lt n 1) -1)
        ((%null? (key-at b i)) -1)
        ((%eq? (key-at b i) k) (%add 2 (%mul 2 i)))
        (else (probe b k (%and (%add i 1) (%sub (cap b) 1)) (%sub n 1)))))
; the word of k's value in a dictionary o's body, or -1 when o has no entry for k
(define (vslot o k)
  (let ((b (%load o T-SLOTS)))
    (if (%null? b) -1 (probe b k (%and (%hash k) (%sub (cap b) 1)) (cap b)))))
(define (body-get o k) (let ((w (vslot o k))) (if (%lt w 0) (quote ()) (%load (%load o T-SLOTS) w))))
(define (body-set o k v)
  (let ((w (vslot o k))) (if (%lt w 0) (put-raw (room o) k v) (%store (%load o T-SLOTS) w v))))
(define (fill-nil ix i) (if (%lt i (%len ix)) (begin (%store ix i (quote ())) (fill-nil ix (%add i 1))) ix))
(define (new-body n) (fill-nil (%alloc (%add 1 (%mul 2 n))) 1))
(define (free-slot b i) (if (%null? (key-at b i)) i (free-slot b (%and (%add i 1) (%sub (cap b) 1)))))
(define (put-raw b k v)
  (let ((i (free-slot b (%and (%hash k) (%sub (cap b) 1)))))
    (begin (%store b (%add 1 (%mul 2 i)) k) (%store b (%add 2 (%mul 2 i)) v) (%store b 0 (%add 1 (%load b 0))))))
; o's body with a free slot for one more key: made, or doubled when it has no quarter left free
(define (room o)
  (let ((b (%load o T-SLOTS)))
    (cond ((%null? b) (let ((nb (new-body 2))) (begin (%store o T-SLOTS nb) nb)))
          ((%le (%add 1 (%load b 0)) (%sub (cap b) (%div (cap b) 4))) b)
          (else (let ((nb (rehash b (new-body (%mul 2 (cap b))) 0))) (begin (%store o T-SLOTS nb) nb))))))
(define (rehash b nb i)
  (if (%lt i (cap b))
      (let ((k (key-at b i)) (v (%load b (%add 2 (%mul 2 i)))))
        (begin (if (%null? k) 0 (if (%null? v) 0 (put-raw nb k v))) (rehash b nb (%add i 1))))
      nb))

; ---- values ----
(define (int? v) (%eq? (%kind v) (quote int)))
(define (ret? r) (if (%eq? (%kind r) (quote list)) (%eq? (%car r) RET) #f))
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
(define (str-lt a b i)
  (let ((x (%symbyte a i)) (y (%symbyte b i)))
    (if (%lt y 0) #f
        (if (%lt x 0) #t
            (if (%eq? x y) (str-lt a b (%add i 1)) (bool (%lt x y)))))))
(define (join-text sep xs)
  (if (%null? xs) EMPTY
      (if (%null? (%cdr xs)) (tostr (%car xs))
          (%symcat (%symcat (tostr (%car xs)) sep) (join-text sep (%cdr xs))))))

; ---- frames: a scope level runs on a frame block [parent, slot 1 .. slot N]. The compile-time scope is a list,
; innermost first, of bindings (name . slot), level marks (a box of the level's next free slot) and language
; marks; a name's address (depth . slot) is static, so reading it is depth parent loads and one slot load.
(define (new-level sc) (%cons (box 1) sc))
(define (mark? e) (%eq? (%kind e) (quote ptr)))
(define (level-box sc) (if (mark? (%car sc)) (%car sc) (level-box (%cdr sc))))
(define (bind1 name sc) (let* ((b (level-box sc)) (i (%load b 0))) (begin (%store b 0 (%add i 1)) (%cons (%cons name i) sc))))
(define (bind-sc names sc) (if (%null? names) sc (bind-sc (%cdr names) (bind1 (%car names) sc))))
; a cell binding: its slot holds a box, made by the binding's statement each time it runs (the slot is negated)
(define (bind-cells names sc)
  (if (%null? names) sc (bind-cells (%cdr names) (let ((b (bind1 (%car names) sc))) (%cons (%cons (%car names) (%neg (%cdr (%car b)))) (%cdr b))))))
; the address of name, or () when no level binds it
(define (addr name sc) (addr-at name sc 0))
(define (addr-at name sc d)
  (cond ((%null? sc) (quote ()))
        ((mark? (%car sc)) (addr-at name (%cdr sc) (%add d 1)))
        ((if (%eq? (%kind (%car sc)) (quote list)) (%eq? (%car (%car sc)) name) #f) (%cons d (%cdr (%car sc))))
        (else (addr-at name (%cdr sc) d))))
(define (up env d) (if (%eq? d 0) env (up (%load env 0) (%sub d 1))))
(define (count xs) (if (%null? xs) 0 (%add 1 (count (%cdr xs)))))
; the k newest bindings of sc, oldest first
(define (fresh k sc acc) (if (%eq? k 0) acc (fresh (%sub k 1) (%cdr sc) (%cons (%car sc) acc))))
; a function's vararg name VA is its last name: it takes the values left over
(define VA (quote vararg-list))
(define (snoc xs x) (if (%null? xs) (list1 x) (%cons (%car xs) (snoc (%cdr xs) x))))
; the slots of the bindings es get the values vals in order (nil past their end; VA the rest)
(define (fill f es vals)
  (cond ((%null? es) f)
        ((%eq? (%car (%car es)) VA) (begin (put f (%cdr (%car es)) vals) f))
        (else (begin (put f (%cdr (%car es)) (first vals)) (fill f (%cdr es) (rest-of vals))))))
(define (put f i v) (if (%lt i 0) (%store f (%neg i) (box v)) (%store f i v)))
; a level of names over sc: body compiles the level's code from its scope; the run makes the frame,
; its parent env, and fills the names from vals. The frame's size is known once the body is compiled.
(define (level-run sc names body)
  (let* ((lsc (bind-sc names (new-level sc))) (es (fresh (count names) lsc (quote ()))) (code (body lsc)) (n (level-size lsc)))
    (fn (env vals) (let ((f (%alloc n))) (begin (%store f 0 env) (code (fill f es vals)))))))
(define (level-size sc) (%load (level-box sc) 0))
; a level of one name, given its value
(define (level-run1 sc name body)
  (let* ((lsc (bind1 name (new-level sc))) (s (%cdr (%car lsc))) (code (body lsc)) (n (level-size lsc)))
    (fn (env v) (let ((f (%alloc n))) (begin (%store f 0 env) (%store f s v) (code f))))))
; a level of no names
(define (level-run0 sc body)
  (let* ((lsc (new-level sc)) (code (body lsc)) (n (level-size lsc)))
    (fn (env) (let ((f (%alloc n))) (begin (%store f 0 env) (code f))))))
; ---- loop levels: a loop body's frame is made once per run of the loop statement when the body makes no closure,
; since only a closure (cx-func's env, capture) keeps a frame past its round. A run's frame then serves every round.
; The runner takes the loop's env (and a round's values); with a closure in the body, each round makes its frame.
(define (frame-node? h) (if (%eq? h (quote func)) #t (%eq? h (quote localfunc))))
(define (makes-closure? t)
  (if (%eq? (%kind t) (quote list)) (if (%null? t) #f (if (frame-node? (%car t)) #t (closure-in? t))) #f))
(define (closure-in? xs)
  (cond ((%null? xs) #f) ((makes-closure? (%car xs)) #t)
        ((%eq? (%kind (%cdr xs)) (quote list)) (closure-in? (%cdr xs))) (else #f)))
(define (new-frame n env) (let ((f (%alloc n))) (begin (%store f 0 env) f)))
; a loop level of no names: runner (fn (env)) for a round
(define (level-loop0 sc ast body)
  (let* ((lsc (new-level sc)) (code (body lsc)) (n (level-size lsc)))
    (if (makes-closure? ast)
        (fn (env) (fn (e) (code (new-frame n e))))
        (fn (env) (let ((f (new-frame n env))) (fn (e) (code f)))))))
; a loop level of one name (a numeric for's variable): runner (fn (env v))
(define (level-loop1 sc ast name body)
  (let* ((lsc (bind1 name (new-level sc))) (s (%cdr (%car lsc))) (code (body lsc)) (n (level-size lsc)))
    (if (makes-closure? ast)
        (fn (env) (fn (e v) (let ((f (new-frame n e))) (begin (%store f s v) (code f)))))
        (fn (env) (let ((f (new-frame n env))) (fn (e v) (begin (%store f s v) (code f))))))))
; a loop level of names (a generic for's variables): runner (fn (env vals))
(define (level-loopn sc ast names body)
  (let* ((lsc (bind-sc names (new-level sc))) (es (fresh (count names) lsc (quote ()))) (code (body lsc)) (n (level-size lsc)))
    (if (makes-closure? ast)
        (fn (env) (fn (e vals) (code (fill (new-frame n e) es vals))))
        (fn (env) (let ((f (new-frame n env))) (fn (e vals) (code (fill f es vals))))))))

; the env of JS's scopes (a list of one-word boxes); Lua's levels are frames
(define (env-box env i) (if (%eq? i 0) (%car env) (env-box (%cdr env) (%sub i 1))))

; ---- expressions: each compiles to (fn (env) value); a list of values to (fn (env) list) ----
(define (cx-const v) (fn (env) v))
(define (cx-apply f as) (fn (env) (let ((fv (f env))) (call fv (quote ()) (if as (as env) (quote ()))))))
(define (cx-bin f a b) (fn (env) (let ((x (a env))) (f x (b env)))))
(define (cx-bink f a k) (fn (env) (f (a env) k)))
(define (cx-and a b) (fn (env) (let ((x (a env))) (if (truthy? x) (b env) x))))
(define (cx-or a b) (fn (env) (let ((x (a env))) (if (truthy? x) x (b env)))))
(define (cx-branch c a b) (fn (env) (if (truthy? (c env)) (a env) (b env))))

; ---- statements: (fn (env) signal); a signal is normal, break, continue, (return . values), or a labelled
; break (BRK . label) or continue (CNT . label). A loop's round gives its body's signal to loop-sig: GO to run
; the next round, else the loop's own result. Lua's loops pass no labels.
(define BRK (quote brk)) (define CNT (quote cnt)) (define GO (quote go))
(define (cs-seq run rest) (fn (env) (let ((r (run env))) (if (%eq? r NORMAL) (rest env) r))))
(define (loop-sig r labels)
  (cond ((%eq? r NORMAL) GO) ((%eq? r CONT) GO) ((%eq? r BREAK) NORMAL)
        ((pair? r) (cond ((%eq? (%car r) CNT) (if (mem? (%cdr r) labels) GO r))
                         ((%eq? (%car r) BRK) (if (mem? (%cdr r) labels) NORMAL r))
                         (else r)))
        (else r)))
; while: the test, then a round, until the body stops the loop
(define (loop-while c b env labels)
  (if (truthy? (c env))
      (let ((s (loop-sig (b env) labels))) (if (%eq? s GO) (loop-while c b env labels) s))
      NORMAL))
; do-while: a round, then the test
(define (loop-do c b env labels)
  (let ((s (loop-sig (b env) labels)))
    (if (%eq? s GO) (if (truthy? (c env)) (loop-do c b env labels) NORMAL) s)))
; a loop whose test is in its body (repeat-until): rounds until the body stops the loop
(define (loop-rounds b env labels)
  (let ((s (loop-sig (b env) labels))) (if (%eq? s GO) (loop-rounds b env labels) s)))
