; src-view.qc: QuenchCode source (qc-read data, mix's residuals) as a coalgebra for fold.qc, and the
; algebras that check the design's axioms over it:
;
; - EFFECTS (law L8, functional core / imperative edge): what a definition does at the edge. An
;   edge operation is a name ending in "!"; a set! of the definition's own variable, and a put!
;   into a table the definition itself made, are not edge operations (nothing outside sees them).
; - GUARDS (law L7, check once): a fact is guarded at most once per region (the arm a guard
;   dominates) and a stable fact never (it is a dependency).
;
; The forms map onto F: an atom or a quote is a leaf; do, a definition's or a fn's body and a let
; (its inits, then its body) Seq; if, and, and cond If (a test dominates the rest); while Loop;
; set! and put! Call with their target as the leaf; a guard (= (kind x) "k") a leaf; any other
; form Call. Virtual nodes (a cond's rest, a while's body) are built as the view needs them.

(define (src-form? x h) (and (= (kind x) "table") (= (get x 1) h)))
(define (guard-form? x)
  (and (src-form? x "=") (= (len x) 3) (src-form? (get x 2) "kind") (src-form? (get x 3) "quote")))

(define SRC-SEQS (record-of '("do" #t "define" #t "fn" #t "let" #t)))
; The view's own leaves: a set!'s or a put!'s target, a binding, a definition's parameters.
(define SRC-LEAVES (record-of '("%set" #t "%put" #t "%name" #t "%params" #t)))

(define (src-shape x)
  (cond ((not (= (kind x) "table")) "prim")
        ((or (= (len x) 0) (src-form? x "quote") (guard-form? x) (get SRC-LEAVES (get x 1))) "prim")
        ((or (src-form? x "if") (src-form? x "and") (src-form? x "cond")) "if")
        ((src-form? x "while") "loop")
        ((get SRC-SEQS (get x 1)) "seq")
        ((src-form? x "%bind") "call")
        (else "call")))

; A let's kids: its bindings, each a Call of its ("%name" name fresh) leaf on its init, then its
; body forms. A binding is fresh when its init makes a table.
(define FRESH (record-of '("table" #t "list" #t "record-of" #t "input" #t "guards" #t)))
(define (let-kid x i)
  (let ((bs (get x 2)))
    (if (<= i (len bs))
        (let ((b (get bs i)))
          (list "%bind" (list "%name" (get b 1) (and (= (kind (get b 2)) "table") (get FRESH (get (get b 2) 1)))) (get b 2)))
        (get x (+ (- i (len bs)) 2)))))

; A definition's or a fn's parameters: one leaf of binds.
(define (params-leaf x)
  (let ((ps (get x 2)) (out (list "%params")))
    (cond ((= (kind ps) "string") out)
          ((= (get x 1) "define") (prepend-rest "%params" ps 2))
          (else (prepend-rest "%params" ps 1)))))

(define (src-arity x)
  (let ((h (get x 1)))
    (cond ((= h "let") (+ (len (get x 2)) (- (len x) 2)))
          ((or (= h "define") (= h "fn")) (- (len x) 1))
          ((= h "do") (- (len x) 1))
          ((or (= h "if") (= h "and") (= h "cond")) 3)
          ((= h "while") 2)
          ((= h "%bind") 2)
          (else (len x)))))

(define (src-kid x i)
  (let ((h (get x 1)))
    (cond ((= h "let") (let-kid x i))
          ((or (= h "define") (= h "fn")) (if (= i 1) (params-leaf x) (get x (+ i 1))))
          ((= h "do") (get x (+ i 1)))
          ((= h "if") (if (< i 3) (get x (+ i 1)) (or (get x 4) "nil")))
          ((= h "and") (and-kid x i))
          ((= h "cond") (cond-kid x i))
          ((= h "while") (if (= i 1) (get x 2) (prepend-rest "do" x 3)))
          ((and (= i 1) (= h "set!")) (list "%set" (get x 2)))
          ((and (= i 1) (= h "put!")) (list "%put" (get x 2)))
          ((= h "%bind") (get x (+ i 1)))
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

(define (prepend-rest h x i)
  (let ((out (list h)))
    (while (<= i (len x))
      (put! out (+ (len out) 1) (get x i))
      (set! i (+ i 1)))
    out))

(define (src-leaf x) x)
(define SRC (record-of '("shape" "src-shape" "arity" "src-arity" "kid" "src-kid" "leaf" "src-leaf")))

; ---- sets of names, as tables name -> #t ----

(define (set-union a b)
  (let ((out (table)))
    (forin (k v) (next a) (put! out k #t))
    (forin (k v) (next b) (put! out k #t))
    out))
(define (set-of k) (record-of (list k #t)))
(define (no-set ctx) (table))
(define (set-names s)
  (let ((out (list)))
    (forin (k v) (next s) (put! out (+ (len out) 1) k))
    out))

; ---- EFFECTS (L8) ----
;
; A Block's effect facts, one set of tagged names: "edge:op" (an edge operation named), "ref:f" (a
; name it reaches), "set:x" and "put:t" (a target), "bind:x" and "fresh:x" (a variable it binds).
; A definition's own edge operations are its edge facts, a set! of a name it does not bind, and a
; put! into a table it did not make; through "ref:" it reaches its callees'.

(define (str-last s) ((get string "sub") s -1))
(define (eff-symbol s)
  (cond ((= s "nil") (table))
        ((= (str-last s) "!") (set-of (.. "edge:" s)))
        (else (set-of (.. "ref:" s)))))

(define (eff-binds leaf from fresh)
  (let ((out (table)) (i from))
    (while (<= i (len leaf))
      (if (= (kind (get leaf i)) "string") (put! out (.. "bind:" (get leaf i)) #t))
      (if fresh (put! out (.. "fresh:" (get leaf i)) #t))
      (set! i (+ i 1)))
    out))

(define (eff-leaf x ctx)
  (cond ((= (kind x) "string") (eff-symbol x))
        ((not (= (kind x) "table")) (table))
        ((= (get x 1) "%set") (set-of (.. "set:" (get x 2))))
        ((= (get x 1) "%put") (set-of (.. "put:" (if (= (kind (get x 2)) "string") (get x 2) "?"))))
        ((= (get x 1) "%name") (eff-binds (list "%name" (get x 2)) 2 (get x 3)))
        ((= (get x 1) "%params") (eff-binds x 2 #f))
        (else (table))))

(define (eff-if c t e ctx) (set-union c (set-union t e)))
(define (eff-loop c b ctx) (set-union c b))
(define EFFECTS (record-of '("prim" "eff-leaf" "seq-unit" "no-set" "seq-cat" "set-union" "call-unit" "no-set"
                             "call-cat" "set-union" "if" "eff-if" "loop" "eff-loop")))

; The edge operations definition facts `s` performs itself.
(define (own-edges s)
  (let ((out (table)))
    (forin (k v) (next s)
      (let ((e (call* own-edge s ((get string "match") k "^(%a+):(.*)$"))))
        (if e (put! out e #t))))
    out))

(define (own-edge s tag name)
  (cond ((= tag "edge") name)
        ((and (= tag "set") (not (get s (.. "bind:" name)))) "set!")
        ((and (= tag "put") (not (get s (.. "fresh:" name)))) "put!")
        (else nil)))

; Each definition of program `forms` to its facts.
(define (definition-facts forms)
  (let ((defs (table)) (i 1))
    (while (<= i (len forms))
      (let ((d (get forms i)))
        (if (and (src-form? d "define") (= (kind (get d 2)) "table"))
            (put! defs (get (get d 2) 1) (hylo EFFECTS SRC d nil))))
      (set! i (+ i 1)))
    defs))

; L8: each core definition (a name not ending in "!") whose own or reached edge operations are not
; empty, as "name: op op..." lines in name order.
(define (core-violations forms)
  (let ((defs (definition-facts forms)) (out (list)))
    (forin (name s) (next defs)
      (if (not (= (str-last name) "!"))
          (let ((edges (reached-edges defs name (table))))
            (if (next edges) (put! out (+ (len out) 1) (.. name (.. ": " (joined (set-names edges)))))))))
    ((get table "sort") out)
    out))

(define (reached-edges defs name seen)
  (let ((out (table)) (s (get defs name)))
    (put! seen name #t)
    (forin (k v) (next (own-edges s)) (put! out k #t))
    (forin (k v) (next s)
      (let ((callee ((get string "match") k "^ref:(.*)$")))
        (if (and callee (get defs callee) (not (get seen callee)))
            (forin (e v2) (next (reached-edges defs callee seen)) (put! out e #t)))))
    out))

(define (joined names)
  ((get table "sort") names)
  ((get table "concat") names " "))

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
(define (gd-again c arm)
  (let ((n 0))
    (forin (k v) (next (get c "all")) (if (get (get arm "all") k) (set! n (+ n 1))))
    n))
(define (gd-if c t e ctx)
  (let ((r (gd-cat c (gd-cat t e))))
    (guards (get r "all") (+ (get r "dup") (+ (gd-again c t) (gd-again c e))) (get r "stable"))))
(define (gd-loop c b ctx) (gd-cat c b))
(define GUARDS (record-of '("prim" "gd-leaf" "seq-unit" "gd-unit" "seq-cat" "gd-cat" "call-unit" "gd-unit"
                            "call-cat" "gd-cat" "if" "gd-if" "loop" "gd-loop")))
