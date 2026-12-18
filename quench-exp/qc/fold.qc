; fold.qc: the one traversal. A Block is the initial algebra of the functor
;
;   F(X) = Prim | Seq X* | If X X X | Loop X X | Call X*
;
; (Loop's two X are its test and its body; Call's first X is the callee.) Everything that walks
; Blocks is one recursion scheme here, given its domain as data (Meijer, Fokkinga and Paterson
; 1991; Gibbons, "Calculating Functional Programs"):
;
; - an algebra, a static table from each F constructor's operation to the name of a global
;   function: "prim" (leaf ctx), "seq-unit" (ctx), "seq-cat" (acc r), "seq-end" (acc ctx),
;   "call-unit", "call-cat", "call-end" likewise, "if" (c t e ctx) and "loop" (c b ctx). Seq X* and
;   Call X* are lists of X, so their algebras are monoids (unit, cat) with an optional end.
;   An algebra with a "test" (r → truthy) runs If and Loop as control: the test's value picks the
;   one branch folded, and Loop folds its body while the test holds;
; - a coalgebra, a static table of observations of a seed: "shape" (the constructor's name),
;   "arity", "kid" (seed i → seed) and "leaf" (seed → the Prim's payload). Observations, not
;   layers: unfolding a seed builds nothing.
;
; (hylo alg co seed ctx) folds the Block co unfolds from seed without building it (the
; hylomorphism alg ∘ F(hylo) ∘ co). The catamorphism `cata` is hylo over OUT, the Block's own
; observations; the anamorphism `ana` is hylo into IN, the Block's constructors. (`fold` is
; mix-fold.qc's folding of a residual primitive; both live in one global namespace.) ctx is passed down
; unchanged: the reader every leaf sees (an environment, a division).
;
; Specialized (mix) to a static algebra and coalgebra, The Trick on the five constructor names
; makes each operation a direct call: the residual is the traversal for that domain, with no
; algebra left in it (P1 on the fold).

(pure)

(define STRUCTURAL '("alg1" "alg2" "alg3" "alg4" "obs1" "obs2" "list-unit" "list-cat" "list-end"))

(define (alg1 alg op a) ((global-get (get alg op)) a))
(define (alg2 alg op a b) ((global-get (get alg op)) a b))
(define (alg3 alg op a b c) ((global-get (get alg op)) a b c))
(define (alg4 alg op a b c d) ((global-get (get alg op)) a b c d))
(define (obs1 co op x) ((global-get (get co op)) x))
(define (obs2 co op x i) ((global-get (get co op)) x i))

; Seq's and Call's monoids: `seq` says which, tested at run time only where the two differ. An
; absent end is the identity.
(define (list-unit alg seq ctx)
  (if (= (get alg "seq-unit") (get alg "call-unit")) (alg1 alg "seq-unit" ctx)
      (if seq (alg1 alg "seq-unit" ctx) (alg1 alg "call-unit" ctx))))
(define (list-cat alg seq acc r)
  (if (= (get alg "seq-cat") (get alg "call-cat")) (alg2 alg "seq-cat" acc r)
      (if seq (alg2 alg "seq-cat" acc r) (alg2 alg "call-cat" acc r))))
(define (list-end alg seq acc ctx)
  (cond ((= (get alg "seq-end") (get alg "call-end")) (if (get alg "seq-end") (alg2 alg "seq-end" acc ctx) acc))
        (seq (if (get alg "seq-end") (alg2 alg "seq-end" acc ctx) acc))
        (else (if (get alg "call-end") (alg2 alg "call-end" acc ctx) acc))))

;A control algebra threads its context instead of reading it: each node's fold is the context
; after it (a Prim's "prim" makes the next one, a Seq passes it along its kids), "test" reads the
; context its condition left, and a Loop folds its body while the test holds. The register file it
; threads is unique, so each update is in place.
;
; Every recursive call is hylo's own (kids are walked by hylo itself, at index i with accumulator
; acc), passing alg and co on: mix's BTA keeps them static at the memoized program point (JGS
; generalization), so one residual traversal serves every Block. Static tests (the algebra's)
; come before dynamic ones, so only one arm is residual.
(define (hylo alg co x ctx) (hylo-at alg co x ctx 0 nil))

(define (hylo-at alg co x ctx i acc)
  (let ((h (obs1 co "shape" x)))
    (cond ((= h "prim") (alg2 alg "prim" (obs1 co "leaf" x) ctx))
          ((get alg "test") (hylo-control alg co x ctx h i))
          ((or (= h "seq") (= h "call"))
           (let ((seq (= h "seq")))
             (cond ((= i 0) (hylo-at alg co x ctx 1 (list-unit alg seq ctx)))
                   ((> i (obs1 co "arity" x)) (list-end alg seq acc ctx))
                   (else (hylo-at alg co x ctx (+ i 1) (list-cat alg seq acc (hylo-at alg co (obs2 co "kid" x i) ctx 0 nil)))))))
          ((= h "if")
           (alg4 alg "if" (hylo-at alg co (obs2 co "kid" x 1) ctx 0 nil) (hylo-at alg co (obs2 co "kid" x 2) ctx 0 nil)
                 (hylo-at alg co (obs2 co "kid" x 3) ctx 0 nil) ctx))
          (else (alg3 alg "loop" (hylo-at alg co (obs2 co "kid" x 1) ctx 0 nil) (hylo-at alg co (obs2 co "kid" x 2) ctx 0 nil) ctx)))))

; A control algebra's fold of node x (shape h) from context ctx: the context after it. A Seq's
; kids from i on; an If's arm the test picks; a Loop's body, then the Loop again, while it holds.
(define (hylo-control alg co x ctx h i)
  (cond ((or (= h "seq") (= h "call"))
         (if (> (+ i 1) (obs1 co "arity" x)) ctx
             (hylo-control alg co x (hylo-at alg co (obs2 co "kid" x (+ i 1)) ctx 0 nil) h (+ i 1))))
        ((= h "if")
         (let ((after (hylo-at alg co (obs2 co "kid" x 1) ctx 0 nil)))
           (hylo-at alg co (obs2 co "kid" x (if (alg1 alg "test" after) 2 3)) after 0 nil)))
        (else
         (let ((after (hylo-at alg co (obs2 co "kid" x 1) ctx 0 nil)))
           (if (alg1 alg "test" after) (hylo-at alg co x (hylo-at alg co (obs2 co "kid" x 2) after 0 nil) 0 nil) after)))))

; ---- the Block: its observations (OUT) and its constructors (IN) ----
;
; A cell-level Block is ("prim" name operand...), ("seq" b...), ("if" c t e), ("loop" c b) or
; ("call" f a...); a Prim's operands are the leaves (r n) register, (k v) constant, (i n)
; immediate, (t n) table register, (s v) string key and (j n) jump target.

(define (record-of kvs) (record-from (table) kvs 1))
(define (record-from t kvs i)
  (if (< i (len kvs)) (record-from (assoc t (get kvs i) (get kvs (+ i 1))) kvs (+ i 2)) t))

(define (block-shape b) (get b 1))
(define (block-arity b) (- (len b) 1))
(define (block-kid b i) (get b (+ i 1)))
(define (block-leaf b) b)
(define OUT (record-of '("shape" "block-shape" "arity" "block-arity" "kid" "block-kid" "leaf" "block-leaf")))

(define (in-leaf leaf ctx) leaf)
(define (in-seq ctx) (list "seq"))
(define (in-call ctx) (list "call"))
(define (in-cat acc r) (conj acc r))
(define (in-if c t e ctx) (list "if" c t e))
(define (in-loop c b ctx) (list "loop" c b))
(define IN (record-of '("prim" "in-leaf" "seq-unit" "in-seq" "seq-cat" "in-cat" "call-unit" "in-call"
                        "call-cat" "in-cat" "if" "in-if" "loop" "in-loop")))

(define (cata alg b ctx) (hylo alg OUT b ctx))
(define (ana co seed) (hylo IN co seed nil))
