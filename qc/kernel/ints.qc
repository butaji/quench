(data FnAt (FnAt (name sym fn-name) (params (seq sym)) (body Term)))
(data FnIn (FnIn (name sym) (params (seq sym)) (body Expr)))
(data Ints
  (Ints (level (-> (sym) int)) (quiet (Tab (or int sym) int)) (raw (Tab (or int sym) int)) (gives (-> (sym) int))
    (told (-> (sym) (pair int (pair int (pair int (or nil (pair (or nil sym) (or nil (pair (seq sym) nil)))))))))))
(data Calls (Loud) (Quiet (names (seq sym))))
;; What the printer knows of a name: a number of some width, a value that never points into the heap, one that always
;; does, or (NOT-INT) one that only the run can tell.
(cells NOT-INT SOME-INT SMALL-INT FLOAT NEVER-SEEN SHORT-INT PLUS-SMALL PLUS-INT PLAIN OBJECT)
(define SHORT-MOST 2147483647)
(define OPEN-ABOVE 2305843009213693952)
(define (items-from d n) (-> (Term int) (seq Term))
  (if (%eq n 0) (all-kids d) (if (pair? d) (items-from (%cdr d) (%sub n 1)) (quote ()))))
(define (one-name d) (-> (Term) (seq sym))
  (if (if (%eq? (%kind d) (quote sym)) (not (if (dyn-true? d) #t (dyn-false? d))) #f) (%cons d (quote ())) (quote ())))
(define (names-of ds) (-> ((seq Term)) (seq sym))
  (if (%null? ds) (quote ()) (app (one-name (%car ds)) (names-of (%cdr ds)))))
(define (over f acc xs) (if (%null? xs) acc (over f (f (%car xs) acc) (%cdr xs))))
(define (no-name? x) (-> (sym) truth) (%eq (%byte-len x) 0))
(define (fn-at t x) (-> ((Tab (or int sym) FnAt) sym) (seq FnAt))
  (let ((e (tab-get t x))) (if (pair? e) (%cons (%cdr e) (quote ())) (quote ()))))
(define (fn-table fns) (-> ((seq FnAt)) (Tab (or int sym) FnAt))
  (let ((t (tab-new (len-from fns 0))))
    (begin (over (fn (f _) (match f ((FnAt x _ _) (begin (%store t (hash-slot t x) (tab-with t x f)) 0)))) 0 fns) t)))
(define (marked xs) (-> ((seq sym)) (Tab (or int sym) int))
  (let ((t (tab-new (len-from xs 0))))
    (begin (over (fn (x _) (begin (%store t (hash-slot t x) (tab-with t x 1)) 0)) 0 xs) t)))
(define (fits-word? i) (-> (int) truth) (%eq (%shr (%shl i 16) 16) i))
(define (calls-all es c) (-> ((seq Expr) Calls) Calls)
  (if (%null? es) c (match c ((Loud) c) (else (calls-all (%cdr es) (calls-in (%car es) c))))))
(define (calls-in e c) (-> (Expr Calls) Calls)
  (match c
    ((Loud) c)
    ((Quiet xs)
     (match e
       ((Name _) c)
       ((Lit v) (if (int? v) (if (fits-word? v) c (Loud)) c))
       ((Let bs b)
        (calls-in b
          (over
            (fn (d got)
              (calls-in
                (match (bind-value d)
                  ((Fun _ in) (if (join-name? (bind-name d)) in (bind-value d)))
                  (else (bind-value d)))
                got))
            c bs)))
       ((If a b o) (calls-in o (calls-in b (calls-in a c))))
       ((Apply h es) (match h ((Name f) (calls-all es (Quiet (%cons f xs)))) (else (Loud))))
       ((Op op es) (if (quiet-op? op) (calls-all es c) (Loud)))
       (else (Loud))))))
(define (quiet-op? h)
  (case h
    ((%add %sub %mul %div %rem %and %or %xor %shl %shr %lt %le %eq %eq? %kindeq %null? %ptr? %small? %flt %fle %feq
       %fadd %fsub %fmul %fdiv %fsqrt %ffloor %i2f %f2i %len %byte-len %symbyte %byte-set %get32 %get64 %put32 %put64
       %car %cdr %cdr! %load %store %at %at! %peek %word %poke %read %write %fetch %addr %block-at %as-block %head
       %state %madvise %written %give %given)
     #t)
    (else #f)))
(define (quiet-fns fns) (-> ((seq FnIn)) (Tab (or int sym) int))
  (settled-marks
    (over
      (fn (f acc)
        (match f
          ((FnIn x _ body)
           (match (calls-in body (Quiet (quote ()))) ((Loud) acc) ((Quiet xs) (%cons (%cons x xs) acc))))))
      (quote ()) fns)))
(define (settled-marks left) (-> ((seq (pair sym (seq sym)))) (Tab (or int sym) int))
  (let* ((at (marked (map (fn (p) (%car p)) left)))
         (next (over (fn (p acc) (if (all-marked? at (%cdr p)) (%cons p acc) acc)) (quote ()) left)))
    (if (%eq (len-from next 0) (len-from left 0)) at (settled-marks next))))
(define (marked? at x) (-> ((Tab (or int sym) int) sym) truth) (%eq (hm-or at x 0) 1))
(define (all-marked? at xs) (-> ((Tab (or int sym) int) (seq sym)) truth) (all? (fn (x) (marked? at x)) xs))
(define (fns-in e acc) (-> (Expr (seq FnIn)) (seq FnIn))
  (match e
    ((Let bs b)
     (fns-in b
       (over
         (fn (c out)
           (match (bind-value c)
             ((Fun ps in) (fns-in in (%cons (FnIn (bind-name c) ps in) out)))
             (else (fns-in (bind-value c) out))))
         acc bs)))
    ((Fun _ b) (fns-in b acc))
    ((If c a o) (fns-in o (fns-in a (fns-in c acc))))
    ((Do es) (over fns-in acc es))
    ((Op _ es) (over fns-in acc es))
    ((Apply h es) (over fns-in (fns-in h acc) es))
    (else acc)))
(define (let-fns e acc) (-> (Expr (seq FnIn)) (seq FnIn))
  (match e
    ((Let bs b)
     (let-fns b
       (over
         (fn (c out)
           (match (bind-value c)
             ((Fun ps in) (%cons (FnIn (bind-name c) ps in) out))
             (else (let-fns (bind-value c) out))))
         acc bs)))
    ((If c a o) (let-fns o (let-fns a (let-fns c acc))))
    ((Do es) (over let-fns acc es))
    ((Op _ es) (over let-fns acc es))
    ((Apply h es) (over let-fns (let-fns h acc) es))
    (else acc)))
(data CallAt (CallAt (from sym) (to sym) (args (seq Expr))))
(data Noted (Noted (given (seq sym)) (counted (seq sym)) (made (seq sym)) (calls (seq CallAt)) (in sym)))
(define (counts? e) (-> (Expr) truth)
  (match e
    ((Lit v) (int? v))
    ((Op op _) (mem? op (PREFIX-OPS)))
    ((Let _ b) (counts? b))
    ((If _ a o) (if (counts? a) (counts? o) #f))
    (else #f)))
(define (tail-counts? used e) (-> ((Tab (or int sym) int) Expr) truth)
  (match e
    ((Let _ b) (tail-counts? used b))
    ((If _ a o) (if (tail-counts? used a) (tail-counts? used o) #f))
    ((Apply _ _) #t)
    ((Do _) #t)
    ((Name x) (marked? used x))
    (else (counts? e))))
(define (raw-noted named wide? n e) (-> ((Tab (or int sym) int) (-> (sym) bool) Noted Expr) Noted)
  (match e
    ((Name x)
     (if (marked? named x)
       (match n ((Noted given counted made calls in) (Noted (%cons x given) counted made calls in)))
       n))
    ((Let bs b) (raw-noted named wide? (raw-noted-binds named wide? n bs) b))
    ((Fun _ b) (raw-noted named wide? n b))
    ((If c a o) (raw-noted named wide? (raw-noted named wide? (raw-noted named wide? n c) a) o))
    ((Do es) (raw-noted-all named wide? n es))
    ((Apply h es)
     (raw-noted-all named wide?
       (match h
         ((Name f)
          (match n ((Noted given counted made calls in) (Noted given counted made (%cons (CallAt in f es) calls) in))))
         (else (raw-noted named wide? n h)))
       es))
    ((Op op es)
     (raw-noted-all named wide?
       (if (mem? op (PREFIX-OPS))
         (match n
           ((Noted given counted made calls in)
            (let ((now (over (fn (a out) (match a ((Name x) (if (wide? x) (%cons x out) out)) (else out))) counted es)))
              (if (%eq? now counted) n (Noted given now made calls in)))))
         n)
       es))
    (else n)))
(define (raw-noted-all named wide? n es) (-> ((Tab (or int sym) int) (-> (sym) bool) Noted (seq Expr)) Noted)
  (if (%null? es) n (raw-noted-all named wide? (raw-noted named wide? n (%car es)) (%cdr es))))
(define (noted-where n) (-> (Noted) sym) (match n ((Noted _ _ _ _ in) in)))
(define (noted-in n x) (-> (Noted sym) Noted)
  (match n ((Noted given counted made calls _) (Noted given counted made calls x))))
(define (raw-noted-binds named wide? n bs) (-> ((Tab (or int sym) int) (-> (sym) bool) Noted (seq Bind)) Noted)
  (if (%null? bs)
    n
    (match (%car bs)
      ((Bind x v)
       (let ((new
               (match v
                 ((Fun _ _) (noted-in (raw-noted named wide? (noted-in n x) v) (noted-where n)))
                 (else (raw-noted named wide? n v)))))
         (raw-noted-binds named wide?
           (if (if (counts? v) (wide? x) #f)
             (match new ((Noted given counted made calls in) (Noted given counted (%cons x made) calls in)))
             new)
           (%cdr bs)))))))
(define (words-to ps as raw acc) (-> ((seq sym) (seq Expr) (Tab (or int sym) int) (seq sym)) (seq sym))
  (if (if (%null? ps) #t (%null? as))
    acc
    (words-to (%cdr ps) (%cdr as) raw
      (if (match (%car as) ((Name x) (marked? raw x)) (else #t)) acc (%cons (%car ps) acc)))))
(define (mark-syms! t xs) (-> ((Tab (or int sym) int) (seq sym)) int)
  (changes t)
  (if (%null? xs) 0 (begin (tab-set t (%car xs) 1) (mark-syms! t (%cdr xs)))))
(define (print-counted-step at wide? calls used)
  (-> ((Tab (or int sym) (seq sym)) (-> (sym) bool) (seq CallAt) (Tab (or int sym) int)) (Tab (or int sym) int))
  (changes used)
  (let ((more
          (over
            (fn (c out)
              (match c
                ((CallAt _ to es)
                 (let ((e (tab-get at to))) (if (pair? e) (counted-args (%cdr e) es wide? used out) out)))))
            (quote ()) calls)))
    (if (%null? more) used (begin (mark-syms! used more) (print-counted-step at wide? calls used)))))
(define (print-counted-on at wide? calls counted)
  (-> ((Tab (or int sym) (seq sym)) (-> (sym) bool) (seq CallAt) (seq sym)) (Tab (or int sym) int))
  (let ((used (tab-new (%add (len-from counted 0) (%len at)))))
    (begin (mark-syms! used counted) (print-counted-step at wide? calls used))))
(define (counted-args ps as wide? used acc)
  (-> ((seq sym) (seq Expr) (-> (sym) bool) (Tab (or int sym) int) (seq sym)) (seq sym))
  (if (if (%null? ps) #t (%null? as))
    acc
    (counted-args (%cdr ps) (%cdr as) wide? used
      (if (marked? used (%car ps))
        (match (%car as) ((Name a) (if (marked? used a) acc (if (wide? a) (%cons a acc) acc))) (else acc))
        acc))))
(define (raw-counted fns closed? wide? n)
  (-> ((seq FnIn) (-> (sym) truth) (-> (sym) bool) Noted) (Tab (or int sym) int))
  (match n
    ((Noted _ counted made calls _)
     (let* ((at (params-table fns)) (used (print-counted-on at wide? calls counted)))
       (settled-raws at (calls-in-rings calls) made
         (over
           (fn (f acc) (match f ((FnIn x ps body) (if (closed? x) (app (keep (fn (p) (marked? used p)) ps) acc) acc))))
           (quote ()) fns))))))
(define (params-table fns) (-> ((seq FnIn)) (Tab (or int sym) (seq sym)))
  (let ((t (tab-new (len-from fns 0))))
    (begin (over (fn (f _) (match f ((FnIn x ps _) (begin (tab-set t x ps) 0)))) 0 fns) t)))
(define (goes-round? xs called) (-> ((seq sym) (-> (sym) (seq sym))) truth)
  (cond ((%null? xs) #f) ((%null? (%cdr xs)) (mem? (%car xs) (called (%car xs)))) (else #t)))
;; A loop is entered once and goes round often: a word that is given at its entry is opened there, and only the calls
;; inside the loop say whether its numbers stay raw.
(define (calls-in-rings calls) (-> ((seq CallAt)) (seq CallAt))
  (let* ((n (len-from calls 0)) (next (tab-new n)) (ring (tab-new n)) (called (fn (x) (tab-list next x))))
    (begin
      (over (fn (c _) (match c ((CallAt from to _) (begin (tab-set next from (%cons to (called from))) 0)))) 0 calls)
      (over
        (fn (xs i)
          (begin (if (goes-round? xs called) (over (fn (x _) (begin (tab-set ring x i) 0)) 0 xs) 0) (%add i 1)))
        1 (rings-by n (map (fn (c) (match c ((CallAt from _ _) from))) calls) called))
      (keep
        (fn (c)
          (match c ((CallAt from to _) (let ((r (hm-or ring to 0))) (if (%eq r 0) #t (%eq r (hm-or ring from 0)))))))
        calls))))
(define (settled-filter! raw words mine acc)
  (-> ((Tab (or int sym) int) (Tab (or int sym) int) (seq sym) (seq sym)) (seq sym))
  (changes raw)
  (if (%null? mine)
    acc
    (let ((p (%car mine)))
      (if (marked? words p)
        (begin (tab-lose raw p) (settled-filter! raw words (%cdr mine) acc))
        (settled-filter! raw words (%cdr mine) (%cons p acc))))))
(define (settled-raws-step at calls raw mine)
  (-> ((Tab (or int sym) (seq sym)) (seq CallAt) (Tab (or int sym) int) (seq sym)) (Tab (or int sym) int))
  (changes raw)
  (let* ((words
           (marked
             (over
               (fn (c out)
                 (match c
                   ((CallAt _ to es) (let ((e (tab-get at to))) (if (pair? e) (words-to (%cdr e) es raw out) out)))))
               (quote ()) calls)))
         (left (settled-filter! raw words mine (quote ()))))
    (if (%eq (len-from left 0) (len-from mine 0)) (marked left) (settled-raws-step at calls raw left))))
(define (settled-raws at calls made mine)
  (-> ((Tab (or int sym) (seq sym)) (seq CallAt) (seq sym) (seq sym)) (Tab (or int sym) int))
  (settled-raws-step at calls (marked (app mine made)) mine))
(define (raw-kind l) (-> (int) int) (case l ((1 2 5 6 7) 1) ((3) 2) (else 0)))
(define (raw-fns fns level closed? used)
  (-> ((seq FnIn) (-> (sym) int) (-> (sym) truth) (Tab (or int sym) int)) (Tab (or int sym) int))
  (let* ((closed (keep (fn (f) (match f ((FnIn x _ _) (closed? x)))) fns))
         (ints (raw-given closed level 1 used))
         (floats (raw-given closed level 2 used))
         (t (tab-new (len-from closed 0))))
    (begin
      (over
        (fn (f _)
          (match f
            ((FnIn x ps _)
             (let ((mask (%add (raw-digits ps level used 4) (%add (hm-or ints x 0) (%mul 2 (hm-or floats x 0))))))
               (if (%eq mask 0) 0 (begin (%store t (hash-slot t x) (tab-with t x mask)) 0))))))
        0 closed)
      t)))
(define (raw-given fns level kind used)
  (-> ((seq FnIn) (-> (sym) int) int (Tab (or int sym) int)) (Tab (or int sym) int))
  (settled-marks
    (over
      (fn (f acc)
        (match f
          ((FnIn x _ body)
           (if (if (%eq (raw-kind (level x)) kind) (if (%eq kind 1) (tail-counts? used body) #t) #f)
             (%cons (%cons x (tail-calls body (quote ()))) acc)
             acc))))
      (quote ()) fns)))
(define (raw-by fns level open n) (-> ((seq FnIn) (-> (sym) int) (Tab (or int sym) int) Noted) (Tab (or int sym) int))
  (let* ((given (match n ((Noted given _ _ _ _) (marked given))))
         (closed? (fn (x) (if (marked? open x) #f (not (marked? given x))))))
    (raw-fns fns level closed? (raw-counted fns closed? (fn (x) (if (%eq (raw-kind (level x)) 1) #t #f)) n))))
(define (raw-digits ps level used unit) (-> ((seq sym) (-> (sym) int) (Tab (or int sym) int) int) int)
  (if (if (%null? ps) #t (%lt 4398046511104 unit))
    0
    (%add (%mul unit (let ((k (raw-kind (level (%car ps))))) (if (if (%eq k 1) (marked? used (%car ps)) #t) k 0)))
      (raw-digits (%cdr ps) level used (%shl unit 2)))))
(define (tail-calls e acc) (-> (Expr (seq sym)) (seq sym))
  (match e
    ((Let _ b) (tail-calls b acc))
    ((If _ a o) (tail-calls a (tail-calls o acc)))
    ((Apply h _) (match h ((Name f) (%cons f acc)) (else (%cons (quote call) acc))))
    ((Do _) (%cons (quote begin) acc))
    (else acc)))
(define (level-of k lo hi) (-> (int int int) int)
  (case k
    ((0) NEVER-SEEN)
    ((1)
     (if (if (%le 0 lo) (%le hi SHORT-MOST) #f)
       SHORT-INT
       (if (if (fits-word? lo) (fits-word? hi) #f)
         (if (%le 0 lo) PLUS-SMALL SMALL-INT)
         (if (if (%le 0 lo) (%lt hi OPEN-ABOVE) #f) PLUS-INT SOME-INT))))
    ((2) FLOAT)
    (else
      (cond
        ;; Nil and proven booleans are immediate, including when no numeric kind joins them.
        ((%eq (%and k 188) 0) (if (if (%eq (%and k 1) 0) #t (if (fits-word? lo) (fits-word? hi) #f)) PLAIN NOT-INT))
        ((%eq (%and k 7) 0) (if (%lt k 64) OBJECT NOT-INT))
        (else NOT-INT)))))
;; The facts of a function's name are of what it gives back; the name itself is a pointer.
(define (ints-of t level told open) (-> (Expr (-> (sym) int) (-> (sym) snfact) (Tab (or int sym) int)) Ints)
  (let* ((fns (fns-in t (quote ()))) (named (marked (map (fn (f) (match f ((FnIn x _ _) x))) fns))))
    (Ints (fn (x) (if (marked? named x) OBJECT (level x))) (quiet-fns fns)
      (let ((own (let-fns t (quote ()))) (wide? (fn (x) (if (%eq (raw-kind (level x)) 1) #t #f))))
        (if
          (any? (fn (f) (match f ((FnIn x ps _) (any? (fn (n) (if (%eq (raw-kind (level n)) 0) #f #t)) (%cons x ps)))))
            own)
          (raw-by own level open
            (raw-noted named wide? (Noted (quote ()) (quote ()) (quote ()) (quote ()) (quote main)) t))
          (tab-new 1)))
      level told)))
(define (int-level i x) (-> (Ints sym) int) (match i ((Ints level _ _ _ _) (level x))))
(define (told-of i x) (-> (Ints sym) snfact) (match i ((Ints _ _ _ _ told) (told x))))
(define (gives-level i f) (-> (Ints sym) int) (match i ((Ints _ _ _ gives _) (gives f))))
(define (raw-mask i x) (-> (Ints sym) int) (match i ((Ints _ _ at _ _) (hm-or at x 0))))
(define (int-fact? l) (-> (int) truth) (case l ((1 2 4 5 6 7) #t) (else #f)))
(define (small-level? l) (-> (int) truth) (case l ((2 5 6) #t) (else #f)))
