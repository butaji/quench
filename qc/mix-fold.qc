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
  (all-constant-from? args 1))

(define (all-constant-from? args i)
  (or (> i (len args))
      (and (constant? (get args i)) (all-constant-from? args (+ i 1)))))

(define (liftable? v) (or (get SCALARS (kind v)) (= (kind v) "string") (= v nil)))

; Concatenation can have any arity. Fold only when every operand is a
; literal string, preserving the evaluation of all other operands.
(define (fold-concat args) (fold-concat-from args 1 ""))
(define (fold-concat-from args i s)
  (if (> i (len args)) (lift s)
      (let ((c (get args i)))
        (if (and (constant? c) (= (kind (const-value c)) "string"))
            (fold-concat-from args (+ i 1) (.. s (const-value c)))
            (lead ".." args)))))

; The residual primitive `op` over residual operands `args`.
(define (fold op args st)
  (cond ((get STABLE op) (fold-stable op args st))
        ((= op "method") (lead "send" args))
        ((= op "call*") (spread args st))
        ((and (= op "kind") (get (get st "facts") (get args 1))) (lift (get (get st "facts") (get args 1))))
        ((and (get FOLDABLE op) (<= (len args) 2) (all-constant? args) (total? op args)) (lift (fold-prim op args)))
        ((= op "..") (fold-concat args))
        ((pure-call? op args) (fold-pure op args st))
        ((and (= op "=") (refuted? (get args 1) (get args 2) st)) #f)
        (else (typed-prim op args st))))

; ---- pure runtime calls ----

; The pure operations: no effect, deterministic, and no throw on scalar operands (numbers, strings,
; booleans). mix folds a call of one of them whose operands are all such scalars at specialization
; time, so the residual carries its value (qc/mix-fold.qc, pure-call?). es-binop is pure for the
; operators of ES-PURE-OPS. src/js/tests.rs checks each one on sample scalars (the purity is checked,
; not assumed). es-mod is left out: its operand may be zero where a run-time error is raised.
(define ES-PURE-FNS
  (list "es-add" "es-sub" "es-mul" "es-div" "es-lt" "es-le" "es-gt" "es-ge"
        "es-strict-eq" "es-strict-neq" "es-abstract-eq" "es-abstract-neq" "es-typeof" "es-binop"))
(define ES-PURE-OPS
  (list "+" "-" "*" "/" "<" "<=" ">" ">=" "===" "!==" "==" "!=" "&" "|" "^" "<<" ">>" ">>>"))

(define PURE-FNS (tag-set ES-PURE-FNS))
(define PURE-OPS (tag-set ES-PURE-OPS))
(define SCALAR-KINDS (tag-set '("int" "float" "boolean" "string")))

(define (pure-call? op args)
  (and (get PURE-FNS op)
       (scalar-constants? args)
       (or (not (= op "es-binop")) (get PURE-OPS (const-value (get args 1))))))

(define (scalar-constants? args)
  (scalar-constants-from? args 1))

(define (scalar-constants-from? args i)
  (or (> i (len args))
      (and (constant? (get args i))
           (get SCALAR-KINDS (kind (const-value (get args i))))
           (scalar-constants-from? args (+ i 1)))))

; The value of the pure call at specialization time (the runtime's own function, so its value is
; the one the residual call would give). The function is the runtime's, loaded where a JS subject is.
(define (pure-value f op args)
  (let ((a (const-value (get args 1)))
        (b (if (> (len args) 1) (const-value (get args 2)) nil))
        (c (if (> (len args) 2) (const-value (get args 3)) nil)))
    (cond ((= (len args) 1) (f a))
          ((= (len args) 2) (f a b))
          (else (f a b c)))))

; A value residual code can spell: a scalar, finite (NaN and the infinities are left to run time).
(define (pure-foldable? v)
  (or (= (kind v) "string") (= (kind v) "boolean") (= (kind v) "int")
      (and (= (kind v) "float") (= (- v v) 0))))

(define (fold-pure op args st)
  (let ((f (global-get op)))
    (if (= f nil)
        (typed-prim op args st)
        (let ((v (pure-value f op args)))
          (if (pure-foldable? v) (lift v) (typed-prim op args st))))))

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
  (concat-lists (spliced-prefix args 1 (tuple0)) c i))

(define (spliced-prefix args i tail)
  (if (>= i (len args)) tail
      (spliced-prefix args (+ i 1) (conj tail (get args i)))))


; The direct call (f args...) of call (f args...): a list's builder its primitive, a method a send.
(define (direct call st)
  (let ((f (get call 1)) (args (rest-of call)))
    (cond ((= f "list%of") (lead "list" args))
          ((= f "concat%of") (fold ".." args st))
          ((= f "send%of") (lead "send" args))
          (else (lead (head f) args)))))

; The call* (f args...) of call: a list's builder list*.
(define (spread-call call)
  (cond ((= (get call 1) "list%of") (prepend "list*" (rest-of call)))
        ((= (get call 1) "return*") call)
        (else (prepend "call*" call))))

(define (rest-of t) (concat-lists (tuple0) t 2))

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
        (let ((key (if holds x (.. x " " k))))
          (let ((branch (assoc facts key (if holds k #t))))
            (sx (get e i) env (assoc st "facts" branch)))))))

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
  (cond ((not (constant? (get args 1))) (lead op args))
        ((= op "stable") (const-value (get args 1)))
        (else (code2 "get" (const-value (get args 1)) (get args 2)))))

; The fact's keys: the global's name, and a field's "global.field".
(define (depend op args st)
  (let ((g (const-value (get args 1))))
    (add-dep g st)
    (if (= op "stable-field") (add-dep (.. g "." (const-value (get args 2))) st))))

(define (add-dep key st)
  (let ((deps (get st "deps")))
    (if (not (has-dep? deps key 1)) (push deps key))))

(define (has-dep? deps key i)
  (and (<= i (len deps))
       (or (= (get deps i) key) (has-dep? deps key (+ i 1)))))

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
      (let ((gname (.. name "%g")) (deps (get st "deps")))
        (put! st "stable" #f)
        (push (get st "defs") (spec-def f key gname st))
        (spec-fn-depend deps 1 name gname st))))

(define (spec-fn-depend deps i name gname st)
  (if (<= i (len deps))
      (do (push (get st "defs") (code3 "depend!" (lift (get deps i)) (lift name) gname))
          (spec-fn-depend deps (+ i 1) name gname st))))
