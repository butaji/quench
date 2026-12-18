; src-view.qc: QuenchCode source (qc-read data, mix's residuals) as a coalgebra for fold.qc, and the
; algebras that check the design's axioms over it:
;
; - GUARDS (law L7, check once): a fact is guarded at most once per region (the arm a guard
;   dominates) and a stable fact never (it is a dependency).
;
; The forms map onto F: an atom or a quote is a leaf; do, a definition's or a fn's body and a let
; (its inits, then its body) Seq; if, and, and cond If (a test dominates the rest); while Loop;
; a guard (= (kind x) "k") a leaf; any other form Call. Virtual nodes (a cond's rest, a while's body) are built as the view needs them.

(pure)

(define (src-form? x h) (and (= (kind x) "table") (= (get x 1) h)))
(define (guard-form? x)
  (and (src-form? x "=") (= (len x) 3) (src-form? (get x 2) "kind") (src-form? (get x 3) "quote")))

(define SRC-SEQS (record-of '("do" #t "define" #t "fn" #t "let" #t)))

(define (src-shape x)
  (cond ((not (= (kind x) "table")) "prim")
        ((or (= (len x) 0) (src-form? x "quote") (guard-form? x)) "prim")
        ((or (src-form? x "if") (src-form? x "and") (src-form? x "cond")) "if")
        ((src-form? x "while") "loop")
        ((get SRC-SEQS (get x 1)) "seq")
        (else "call")))

; A let's kids: its bindings' inits, then its body forms.
(define (let-kid x i)
  (let ((bs (get x 2)))
    (if (<= i (len bs)) (get (get bs i) 2) (get x (+ (- i (len bs)) 2)))))

(define (src-arity x)
  (let ((h (get x 1)))
    (cond ((= h "let") (+ (len (get x 2)) (- (len x) 2)))
          ((or (= h "define") (= h "fn")) (- (len x) 2))
          ((= h "do") (- (len x) 1))
          ((or (= h "if") (= h "and") (= h "cond")) 3)
          ((= h "while") 2)
          (else (len x)))))

(define (src-kid x i)
  (let ((h (get x 1)))
    (cond ((= h "let") (let-kid x i))
          ((or (= h "define") (= h "fn")) (get x (+ i 2)))
          ((= h "do") (get x (+ i 1)))
          ((= h "if") (if (< i 3) (get x (+ i 1)) (or (get x 4) "nil")))
          ((= h "and") (and-kid x i))
          ((= h "cond") (cond-kid x i))
          ((= h "while") (if (= i 1) (get x 2) (prepend-rest "do" x 3)))
          (else (get x i)))))

; (and a b...) is (if a (and b...) #f); (cond (t b...) rest...) is (if t (do b...) (cond rest...)).
(define (and-kid x i)
  (cond ((= i 1) (or (get x 2) #t))
        ((= i 2) (if (> (len x) 2) (prepend-rest "and" x 3) #t))
        (else #f)))

(define (cond-kid x i)
  (let ((c (get x 2)))
    (cond ((not c) (if (= i 1) #f "nil"))
          ((= i 1) (if (= (get c 1) "else") #t (get c 1)))
          ((= i 2) (prepend-rest "do" c 2))
          (else (prepend-rest "cond" x 3)))))

; (h x[i] x[i+1] ...).
(define (prepend-rest h x i) (rest-from x i (list h)))

(define (src-leaf x) x)
(define SRC (record-of '("shape" "src-shape" "arity" "src-arity" "kid" "src-kid" "leaf" "src-leaf")))

; ---- sets of names, as tables name -> #t ----

(define (set-union a b) (set-into (set-into (table) a (next a nil)) b (next b nil)))
; Set s with the names of t from key k on.
(define (set-into s t k) (if (= k nil) s (set-into (assoc s k #t) t (next t k))))
(define (set-of k) (assoc (table) k #t))
(define (no-set ctx) (table))
(define (set-names s) (names-from s (next s nil) (list)))
(define (names-from s k out) (if (= k nil) out (names-from s (next s k) (conj out k))))

; ---- GUARDS (L7) ----
;
; A Block's guards: "all" the set of facts it tests, "dup" the tests of a fact already proved in
; their region, "stable" the tests of a stable fact. A test's region is its If's arms: a fact the
; test proves (or refutes) holds in both.

(define (guard-key x)
  (cond ((guard-form? x) (.. (sexp (get (get x 2) 2)) (.. " is " (get (get x 3) 2))))
        ((and (src-form? x "prim") (get GUARD-KINDS (get PRIM-KIND (get x 2)))) (sexp x))
        (else nil)))
(define GUARD-KINDS (record-of '("test" #t "opt" #t)))

(define (stable-subject? x)
  (and (guard-form? x) (= (kind (get (get x 2) 2)) "table")
       (or (src-form? (get (get x 2) 2) "stable") (src-form? (get (get x 2) 2) "stable-field"))))

(define (guards r dup stable) (record-of (list "all" r "dup" dup "stable" stable)))
(define (gd-leaf x ctx)
  (let ((k (guard-key x)))
    (guards (if k (set-of k) (table)) 0 (if (stable-subject? x) 1 0))))
(define (gd-unit ctx) (guards (table) 0 0))
(define (gd-cat a b)
  (guards (set-union (get a "all") (get b "all")) (+ (get a "dup") (get b "dup")) (+ (get a "stable") (get b "stable"))))
(define (gd-again c arm) (again-from (get c "all") (get arm "all") (next (get c "all") nil) 0))
(define (again-from tests arm k n)
  (cond ((= k nil) n)
        ((get arm k) (again-from tests arm (next tests k) (+ n 1)))
        (else (again-from tests arm (next tests k) n))))
(define (gd-if c t e ctx)
  (let ((r (gd-cat c (gd-cat t e))))
    (guards (get r "all") (+ (get r "dup") (+ (gd-again c t) (gd-again c e))) (get r "stable"))))
(define (gd-loop c b ctx) (gd-cat c b))
(define GUARDS (record-of '("prim" "gd-leaf" "seq-unit" "gd-unit" "seq-cat" "gd-cat" "call-unit" "gd-unit"
                            "call-cat" "gd-cat" "if" "gd-if" "loop" "gd-loop")))
