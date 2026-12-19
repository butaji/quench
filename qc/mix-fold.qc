;; legacy: mutates
; mix-fold.qc: the facts mix folds into residual code, part of the specializer (mix-spec.qc).
; A residual operation folds when what it reads is a fact of one of three binding times:
;
; - static: a constant operand, so the operation's value;
; - dynamic, proved once: a guard (= (kind x) "k") on a variable no set! writes makes the
;   variable's kind a fact for the whole branch it dominates, so a later test of it folds and the
;   check happens once per region;
; - stable: (stable g) and (stable-field g k), a global or one of its fields that rarely changes
;   (a constant, a method's implementation, a shape's layout), fold to their values now under a
;   dependency. The residual function records its dependencies; stable-set! and stable-put!
;   (mix-prelude.qc) revert each dependent to its generic version, which reads the fact, in
;   O(dependents), and its users pay nothing per use.

(define FOLDABLE (tag-set '("+" "-" "*" "/" "^" "&" "|" "~" "<<" ">>" "=" "<" "<=" ">" ">=" "not" ".."
                            "kind" "int+" "int-" "int*" "float/")))
(define STABLE (tag-set '("stable" "stable-field")))
; The kinds of value residual code spells as themselves.
(define SCALARS (tag-set '("int" "float" "boolean")))

; Whether residual code `c` is a constant, and its value.
(define (constant? c)
  (let ((k (kind c)))
    (or (get SCALARS k) (= c "nil") (and (= k "table") (= (get c 1) "quote")))))

(define (const-value c)
  (cond ((= c "nil") nil)
        ((= (kind c) "table") (get c 2))
        (else c)))

(define (all-constant? args)
  (let ((all #t) (i 1))
    (while (and all (<= i (len args)))
      (set! all (constant? (get args i)))
      (set! i (+ i 1)))
    all))

(define (liftable? v) (or (get SCALARS (kind v)) (= (kind v) "string") (= v nil)))

; The residual primitive `op` over residual operands `args`.
(define (fold op args st)
  (cond ((get STABLE op) (fold-stable op args st))
        ((= op "method") (prepend "send" args))
        ((= op "call*") (spread args st))
        ((and (= op "kind") (get (get st "facts") (get args 1))) (lift (get (get st "facts") (get args 1))))
        ((and (get FOLDABLE op) (<= (len args) 2) (all-constant? args) (total? op args)) (lift (fold-prim op args)))
        ((and (= op "=") (refuted? (get args 1) (get args 2) st)) #f)
        (else (typed-prim op args st))))

; ---- argument chains ----

; An interpreter passes a call's arguments as a chain (mix-prelude.qc): (call* f a... c), c a
; vals%cons of one value each ending in a vals%none, or in one operand passing all its values.
; Each link folds as it is made: a chain of single values is the direct call of its values, and
; one ending in an operand the call* of them and it, so the call is (f a b) as the subject wrote it.
(define (spread args st)
  (let ((c (get args (len args))))
    (cond ((or (headed? c "vals%none") (headed? c "vals%cons")) (direct (spliced args c 2) st))
          ((and (headed? c "call*") (= (get c 2) "vals%cons")) (spread-call (spliced args c 3)))
          (else (spread-call args)))))

(define (headed? c h) (and (= (kind c) "table") (= (get c 1) h)))

; args but the last, then chain c's items from index i.
(define (spliced args c i)
  (let ((out (tuple0)) (j 1))
    (while (< j (len args))
      (code-add! out (get args j))
      (set! j (+ j 1)))
    (while (<= i (len c))
      (code-add! out (get c i))
      (set! i (+ i 1)))
    out))

; The direct call (f args...) of call (f args...): a list's builder its primitive, a method a send.
(define (direct call st)
  (let ((f (get call 1)) (args (rest-of call)))
    (cond ((= f "list%of") (prepend "list" args))
          ((= f "concat%of") (fold ".." args st))
          ((= f "send%of") (prepend "send" args))
          (else (prepend (head f) args)))))

; The call* (f args...) of call: a list's builder list*.
(define (spread-call call)
  (cond ((= (get call 1) "list%of") (prepend "list*" (rest-of call)))
        ((= (get call 1) "return*") call)
        (else (prepend "call*" call))))

(define (rest-of t)
  (let ((out (tuple0)) (i 2))
    (while (<= i (len t))
      (code-add! out (get t i))
      (set! i (+ i 1)))
    out))

; Whether op cannot fail on the constant operands: folding never moves a run-time error (a
; string in arithmetic, a fractional bitwise operand, a mixed comparison) to specialization time.
(define BITWISE (tag-set '("&" "|" "~" "<<" ">>")))
(define ORDERS (tag-set '("<" "<=" ">" ">=")))

(define (total? op args)
  (let ((a (kind (const-value (get args 1)))) (b (kind (const-value (get args (len args))))))
    (cond ((or (= op "=") (= op "not") (= op "kind")) #t)
          ((get BITWISE op) (and (= a "int") (= b "int")))
          ((or (= op "/") (= op "float/")) (and (number-kind? a) (number-kind? b) (not (= (const-value (get args (len args))) 0))))
          ((= op "..") (and (or (= a "string") (get SCALARS a)) (or (= b "string") (get SCALARS b))
                            (not (= a "boolean")) (not (= b "boolean"))))
          ((get ORDERS op) (or (and (= a "string") (= b "string")) (and (number-kind? a) (number-kind? b))))
          (else (and (number-kind? a) (number-kind? b))))))

(define (number-kind? k) (or (= k "int") (= k "float")))

(define (fold-prim op args)
  (if (= (len args) 1)
      (prim1 op (const-value (get args 1)))
      (prim2 op (const-value (get args 1)) (const-value (get args 2)))))

; ---- guards ----

; The variable a residual test (= (kind x) "k") guards, when no set! writes it.
(define (guard-var a b st)
  (and (= (kind a) "table") (= (get a 1) "kind") (= (kind (get a 2)) "string")
       (not (get (get st "mut") (get a 2))) (= (kind b) "table") (= (get b 1) "quote")
       (get a 2)))

(define (guard-test? c st)
  (and (= (kind c) "table") (= (get c 1) "=") (= (len c) 3) (guard-var (get c 2) (get c 3) st)))

(define (refuted? a b st)
  (let ((x (guard-var a b st)))
    (and x (get (get st "facts") (.. x " " (get b 2))))))

; ("IFD" test then else): a constant test picks its branch; a guard is a fact in each branch. A nil
; else is left out, as (if c t) means it.
(define (sd-if e env st)
  (let ((c (sx (get e 2) env st)))
    (if (constant? c)
        (if (const-value c) (sx (get e 3) env st) (sx (get e 4) env st))
        (let ((t (under-guard c #t e 3 env st)) (f (under-guard c #f e 4 env st)))
          (if (= f "nil") (code2 "if" c t) (code3 "if" c t f))))))

; Branch e[i], where test `c` came out `holds`: x's kind is k, or is not k. It unfolds where sd-if
; calls it (JGS 1993 section 5.5), so mix's own BTA keeps the branch static.
(define STRUCTURAL '("under-guard"))

(define (under-guard c holds e i env st)
  (if (not (guard-test? c st))
      (sx (get e i) env st)
      (let ((facts (get st "facts")) (x (get (get c 2) 2)) (k (get (get c 3) 2)))
        (let ((key (if holds x (.. x " " k))) (old nil))
          (set! old (get facts key))
          (put! facts key (if holds k #t))
          (let ((r (sx (get e i) env st)))
            (put! facts key old)
            r)))))

; ---- stable facts ----

(define (fold-stable op args st)
  (if (and (get st "stable") (all-constant? args))
      (let ((v (stable-value op args)))
        (if (liftable? v)
            (do (depend op args st) (lift v))
            (generic op args)))
      (generic op args)))

(define (stable-value op args)
  (let ((g (global-get (const-value (get args 1)))))
    (if (= op "stable") g (get g (const-value (get args 2))))))

; The read itself: the global, or its field.
(define (generic op args)
  (cond ((not (constant? (get args 1))) (prepend op args))
        ((= op "stable") (const-value (get args 1)))
        (else (code2 "get" (const-value (get args 1)) (get args 2)))))

; The fact's keys: the global's name, and a field's "global.field".
(define (depend op args st)
  (let ((g (const-value (get args 1))))
    (add-dep g st)
    (if (= op "stable-field") (add-dep (.. g "." (const-value (get args 2))) st))))

(define (add-dep key st)
  (let ((deps (get st "deps")) (i 1) (hit #f))
    (while (<= i (len deps))
      (if (= (get deps i) key) (set! hit #t))
      (set! i (+ i 1)))
    (if (not hit) (push deps key))))

; ("GGET" name): a constant name is the global itself.
(define (sd-gget e env st)
  (let ((n (sx (get e 2) env st)))
    (if (constant? n) (const-value n) (code1 "global-get" n))))

; Function f specialized to `key` as `name`, under stable facts: when it relied on any, its
; generic version `name%g` too, and each dependency registered.
(define (spec-fn f key name st)
  (put! st "deps" (table))
  (put! st "stable" #t)
  (push (get st "defs") (spec-def f key name st))
  (if (> (len (get st "deps")) 0)
      (let ((gname (.. name "%g")) (deps (get st "deps")) (i 1))
        (put! st "stable" #f)
        (push (get st "defs") (spec-def f key gname st))
        (while (<= i (len deps))
          (push (get st "defs") (code3 "depend!" (lift (get deps i)) (lift name) gname))
          (set! i (+ i 1))))))
