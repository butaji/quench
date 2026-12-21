; Copy propagation after arity raising and inlining. The specializer makes
; fresh locals, tuple components have distinct suffixes and inlining renames
; every binder apart. A definition therefore has one binding per local name,
; even across nested functions. Scan writes in closures before removing any
; lets, since a copy of a mutable variable captures its value at that point.

(define (simplify-raised defs entry)
  (copy-defs (share-defs (inline-single defs entry)) 1 (list)))

; ---- shared residual functions ----
; A subterm of residual code of at least SHARE-MIN nodes that occurs at least twice becomes one
; residual function, called from each occurrence, not copied into each: a dispatch over dynamic
; data inlines the same helper into every branch. Occurrences are equal up to the names of the
; locals they bind. The locals an occurrence reads from its enclosing definition are the shared
; function's parameters, under the names of its first occurrence; each call passes its own. A
; subterm is not shared when it binds a local it reads, writes a local, holds a form that leaves
; it (return, goto, label, break), quotes data or has varargs. A round may share subterms of
; bodies shared in an earlier round, so rounds repeat while they add functions.
; Pure: state is threaded (a probe's state, the round's state), never mutated.

(define SHARE-MIN 4)
(define SHARE-ROUNDS 3)
(define SHARE-ESCAPES (tag-set '("return" "return*" "goto" "label" "break" "quote")))

(define (share-defs defs) (share-rounds defs 1))

(define (share-rounds defs r)
  (let ((next (share-round defs)))
    (cond ((= (len next) (len defs)) defs)
          ((>= r SHARE-ROUNDS) next)
          (else (share-rounds next (+ r 1))))))

(define (share-round defs)
  (let ((counts (share-count-all defs 1 (table))))
    (let ((r (share-rewrite-all defs 1 counts (share-rw0 (len defs)) (tuple0))))
      (if (= (get (get r 2) "nd") 0) (get r 1) (concat-lists (share-new-defs (get r 2) 1 (tuple0)) (get r 1) 1)))))

; The round's state: the number of its base definitions, new functions made, the name of each
; shared key and the new definitions by number.
(define (share-rw0 n) (assoc (assoc (assoc (assoc (table) "base" n) "nd" 0) "sh" (table)) "defs" (table)))

(define (share-count-all defs i counts)
  (if (> i (len defs)) counts
      (let ((d (get defs i)))
        (share-count-all defs (+ i 1) (if (share-def? d) (get (share-count (get d 3) (share-ctx d) counts) 1) counts)))))

(define (share-def? d) (and (= (get d 1) "define") (= (len d) 3)))

; (list the definitions with their shared occurrences replaced, the round's state).
(define (share-rewrite-all defs i counts rw out)
  (if (> i (len defs)) (list out rw)
      (let ((d (get defs i)))
        (if (share-def? d)
            (let ((r (share-rewrite (get d 3) (share-ctx d) counts rw)))
              (share-rewrite-all defs (+ i 1) counts (get r 2)
                                 (conj out (if (= (get r 1) (get d 3)) d (code2 "define" (get d 2) (get r 1))))))
            (share-rewrite-all defs (+ i 1) counts rw (conj out d))))))

(define (share-new-defs rw i out)
  (if (> i (get rw "nd")) out (share-new-defs rw (+ i 1) (conj out (get (get rw "defs") i)))))

; The context of definition d: the names of its parameters and the locals its body binds (loc),
; and the names it assigns (asg).
(define (share-ctx d)
  (let ((asg (share-assigns (get d 3) (table))))
    (assoc (assoc (table) "loc" (share-binders (get d 3) (share-params (get d 2) 2 (table)))) "asg" asg)))

; The names c binds (as keys of out), those of its binding forms with a name in place.
(define (share-binders c out)
  (if (or (not (= (kind c) "table")) (= (get c 1) "quote")) out
      (share-binders-from c 1 (share-binding c out))))

(define (share-binders-from c i out)
  (if (> i (len c)) out (share-binders-from c (+ i 1) (share-binders (get c i) out))))

(define (share-binding c out)
  (let ((h (get c 1)))
    (cond ((= h "let") (share-pairs (get c 2) 1 out))
          ((or (= h "fn") (= h "forin")) (share-names (get c 2) 1 out))
          ((= h "let-values") (share-names (get (get c 2) 1) 1 out))
          ((= h "for") (share-name-of (get c 2) out))
          (else out))))

(define (share-pairs bs i out)
  (if (or (not (= (kind bs) "table")) (> i (len bs))) out
      (share-pairs bs (+ i 1) (share-name-of (get bs i) out))))

(define (share-names vs i out)
  (if (or (not (= (kind vs) "table")) (> i (len vs))) out
      (share-names vs (+ i 1) (if (= (get vs i) "...") out (share-name-of (get vs i) out)))))

; out with the name of binding b (a string, or the first item of a pair) bound.
(define (share-name-of b out)
  (cond ((= (kind b) "string") (assoc out b #t))
        ((and (= (kind b) "table") (= (kind (get b 1)) "string")) (assoc out (get b 1) #t))
        (else out)))

(define (share-params sig i out)
  (if (or (not (= (kind sig) "table")) (> i (len sig))) out
      (share-params sig (+ i 1) (assoc out (get sig i) #t))))

(define (share-assigns c asg)
  (if (not (= (kind c) "table")) asg
      (share-assigns-from c 1 (cond ((and (= (get c 1) "set!") (= (kind (get c 2)) "string")) (assoc asg (get c 2) #t))
                                    ((and (= (get c 1) "set-values!") (= (kind (get c 2)) "table")) (share-assigned (get c 2) 1 asg))
                                    (else asg)))))

(define (share-assigned names i asg)
  (if (> i (len names)) asg (share-assigned names (+ i 1) (share-name-of (get names i) asg))))

(define (share-assigns-from c i asg)
  (if (> i (len c)) asg (share-assigns-from c (+ i 1) (share-assigns (get c i) asg))))

; Each walk is post-order and returns, with its result, two facts of the subterm as it was: whether
; it holds a form that may not move into a function (a "..." name, or a head in SHARE-ESCAPES,
; quote among them) and its size in nodes. A node's facts come from its items' facts in one step, so
; a walk is linear in the code, not in the code times its depth.

; Whether a leaf (any non-table) may not move: the varargs name.
(define (share-leaf-blocked? c) (if (= (kind c) "string") (= c "...") #f))

; The probe of subterm c, not blocked and of `size` nodes, in context ctx: its state with the key of
; c under "key", or #f when c is too small or cannot be shared.
(define (share-probe c ctx size)
  (if (< size SHARE-MIN) #f
      (let ((r (share-enc c (share-state ctx c))))
        (if (get (get r 2) "bad") #f (assoc (get r 2) "key" (get r 1))))))

(define (share-state ctx c)
  (assoc (assoc (assoc (assoc (assoc (assoc (assoc (assoc (assoc (table)
    "loc" (get ctx "loc"))
    "asg" (get ctx "asg"))
    "bnd" (share-binders c (table)))
    "ren" (table))
    "nb" 0)
    "fr" (table))
    "fl" (table))
    "nf" 0)
    "bad" #f))

; The key of code c and the state after it, as (list key state). Equal keys are occurrences equal
; up to the names of their bound locals, and up to the names of the locals they read, which are
; numbered in order of first occurrence (the state's "fl", by number).
(define (share-enc c st)
  (let ((k (kind c)))
    (cond ((= k "string") (share-name c st))
          ((= k "table") (let ((r (share-items c 1 st))) (list (.. "(" (get r 1) ")") (get r 2))))
          ((= k "int") (list (.. "i" c) st))
          ((= k "float") (list (.. "d" c) st))
          ((= k "boolean") (list (if c "t" "f") st))
          ((= k "nil") (list "z" st))
          (else (list "?" (assoc st "bad" #t))))))

(define (share-items c i st)
  (if (> i (len c)) (list "" st)
      (let ((r (share-enc (get c i) st)))
        (let ((rest (share-items c (+ i 1) (get r 2))))
          (list (.. (get r 1) " " (get rest 1)) (get rest 2))))))

(define (share-name c st)
  (cond ((get (get st "bnd") c) (share-bound c st))
        ((get (get st "loc") c) (share-free c st))
        (else (list (.. "s" (len c) ":" c) st))))

(define (share-bound c st)
  (let ((ren (get st "ren")))
    (if (= (get ren c) nil)
        (let ((n (+ (get st "nb") 1)))
          (list (.. "#" n) (assoc (assoc st "nb" n) "ren" (assoc ren c n))))
        (list (.. "#" (get ren c)) st))))

(define (share-free c st)
  (let ((st1 (if (get (get st "asg") c) (assoc st "bad" #t) st)) (fr (get st "fr")))
    (if (= (get fr c) nil)
        (let ((n (+ (get st1 "nf") 1)))
          (list (.. "@" n) (assoc (assoc (assoc st1 "nf" n) "fr" (assoc fr c n)) "fl" (assoc (get st1 "fl") n c))))
        (list (.. "@" (get fr c)) st1))))

(define (share-bump counts key)
  (let ((n (get counts key)))
    (assoc counts key (if (= n nil) 1 (+ n 1)))))

; A node's own escape: its head in SHARE-ESCAPES.
(define (share-escapes? c) (if (get SHARE-ESCAPES (get c 1)) #t #f))

; The occurrences a count sees are those the rewrite reaches (below). Each count is
; (list counts blocked size), the facts of c.
(define (share-count c ctx counts)
  (cond ((not (= (kind c) "table")) (list counts (share-leaf-blocked? c) 0))
        ((= (get c 1) "quote") (list counts #t 0))
        (else
         (let ((r (share-kids-count c 1 ctx counts 0 (share-escapes? c) 1)))
           (if (get r 2) r
               (let ((st (share-probe c ctx (get r 3))))
                 (if st (list (share-bump (get r 1) (get st "key")) #f (get r 3)) r)))))))

(define (share-keep-count c ctx counts kids)
  (cond ((not (= (kind c) "table")) (list counts (share-leaf-blocked? c) 0))
        ((= (get c 1) "quote") (list counts #t 0))
        (else (share-kids-count c 1 ctx counts kids (share-escapes? c) 1))))

(define (share-kids-count c i ctx counts mode blocked size)
  (if (> i (len c)) (list counts blocked size)
      (let ((r (share-kid-count c i ctx counts mode)))
        (share-kids-count c (+ i 1) ctx (get r 1) mode (or blocked (get r 2)) (+ size (get r 3))))))

(define (share-kid-count c i ctx counts mode)
  (cond ((= mode 1) (share-keep-count (get c i) ctx counts 2))
        ((and (= mode 0) (= i 2) (share-binding-head? c)) (share-keep-count (get c i) ctx counts 1))
        (else (share-count (get c i) ctx counts))))

; A binding form's second item (its bindings, parameters or names) and the pairs of its bindings
; are structure, not expressions: they are never shared, though the values in them are. A
; node's mode says how its items are reached: 0 as an expression (the binding rule applies), 1 as
; a bindings list (its items are pairs: mode 2), 2 as a pair (its items are expressions).

(define (share-binding-head? c)
  (let ((h (get c 1)))
    (or (= h "let") (= h "fn") (= h "forin") (= h "let-values") (= h "for") (= h "set-values!"))))

; (list code state blocked size): c with each shared occurrence replaced by its call, and the facts
; of c as it was. An occurrence's own code is left for the next round. Its items are rewritten first
; (the walk is post-order); an occurrence drops their rewrite and keeps the state from before them,
; so the result is the top-down rewrite's.
(define (share-rewrite c ctx counts rw)
  (cond ((not (= (kind c) "table")) (list c rw (share-leaf-blocked? c) 0))
        ((= (get c 1) "quote") (list c rw #t 0))
        (else
         (let ((r (share-kids c 1 ctx counts rw 0 (tuple0) #f (share-escapes? c) 1)))
           (if (get r 3) r
               (let ((st (share-probe c ctx (get r 4))))
                 (if (and st (share-worth? st counts (get r 4)))
                     (let ((o (share-occur c st rw))) (list (get o 1) (get o 2) #f (get r 4)))
                     r)))))))

(define (share-keep c ctx counts rw mode)
  (cond ((not (= (kind c) "table")) (list c rw (share-leaf-blocked? c) 0))
        ((= (get c 1) "quote") (list c rw #t 0))
        (else (share-kids c 1 ctx counts rw mode (tuple0) #f (share-escapes? c) 1))))

; (list node state blocked size): c with its items rewritten by the mode's rules; c itself when none
; changed.
(define (share-kids c i ctx counts rw mode out changed blocked size)
  (if (> i (len c)) (list (if changed out c) rw blocked size)
      (let ((r (share-kid c i ctx counts rw mode)))
        (share-kids c (+ i 1) ctx counts (get r 2) mode (conj out (get r 1))
                    (or changed (not (= (get r 1) (get c i)))) (or blocked (get r 3)) (+ size (get r 4))))))

(define (share-kid c i ctx counts rw mode)
  (cond ((= mode 1) (share-keep (get c i) ctx counts rw 2))
        ((and (= mode 0) (= i 2) (share-binding-head? c)) (share-keep (get c i) ctx counts rw 1))
        (else (share-rewrite (get c i) ctx counts rw))))

; Whether sharing the subterm st describes (size nodes) saves code: each copy but one costs it.
(define (share-worth? st counts size)
  (let ((n (get counts (get st "key"))))
    (and (>= n 2) (> (* (- n 1) size) (* n (get st "nf"))))))

; (list call state): the call of the shared function of occurrence c, made on its first occurrence.
(define (share-occur c st rw)
  (let ((key (get st "key")))
    (if (= (get (get rw "sh") key) nil)
        (let ((rw2 (share-new c st rw)))
          (list (share-args st 1 (list (get (get rw2 "sh") key))) rw2))
        (list (share-args st 1 (list (get (get rw "sh") key))) rw))))

(define (share-new c st rw)
  (let ((k (+ (get rw "nd") 1)) (name (.. "shr%" (+ (get rw "base") (+ (get rw "nd") 1)))))
    (assoc (assoc (assoc rw "nd" k) "sh" (assoc (get rw "sh") (get st "key") name))
           "defs" (assoc (get rw "defs") k (code2 "define" (share-sig name st 1 (list name)) c)))))

(define (share-sig name st i sig)
  (if (> i (get st "nf")) sig (share-sig name st (+ i 1) (conj sig (get (get st "fl") i)))))

(define (share-args st i out)
  (if (> i (get st "nf")) out (share-args st (+ i 1) (conj out (get (get st "fl") i)))))

(define (copy-defs defs i out)
  (if (> i (len defs)) out
      (let ((d (get defs i)))
        (copy-defs defs (+ i 1)
          (conj out
            (if (and (ar-def? d) (= (len d) 3))
                (let ((b (get d 3)))
                  (code2 "define" (get d 2) (copy-code b (copy-params (get d 2) 2 (table)) (copy-writes b (table)))))
                d))))))

(define (copy-params sig i env)
  (if (> i (len sig)) env
      (copy-params sig (+ i 1) (assoc env (get sig i) (get sig i)))))

(define (copy-writes c out)
  (cond ((or (not (= (kind c) "table")) (= (get c 1) "quote")) out)
        ((= (get c 1) "set!") (copy-write-items c 3 (assoc out (get c 2) #t)))
        ((= (get c 1) "set-values!") (copy-write-items c 3 (copy-assigned (get c 2) 1 out)))
        (else (copy-write-items c 1 out))))

(define (copy-assigned names i out)
  (if (> i (len names)) out (copy-assigned names (+ i 1) (assoc out (get names i) #t))))

(define (copy-write-items c i out)
  (if (> i (len c)) out (copy-write-items c (+ i 1) (copy-writes (get c i) out))))

(define (copy-code c env written)
  (cond ((= (kind c) "string") (let ((v (get env c))) (if (= v nil) c v)))
        ((or (not (= (kind c) "table")) (= (get c 1) "quote")) c)
        ((= (get c 1) "fn")
         (copy-items c 3 (copy-params (get c 2) 1 env) written (tuple2 "fn" (get c 2))))
        ((and (= (get c 1) "let") (= (len c) 3))
         (copy-let (get c 2) 1 (get c 3) env written (tuple0)))
        (else (copy-items c 1 env written (tuple0)))))

(define (copy-items c i env written out)
  (if (> i (len c)) out
      (copy-items c (+ i 1) env written (conj out (copy-code (get c i) env written)))))

; Only generated locals and scalar literals can stand for a binding. Globals
; may change across calls, and rebuilding quoted compound data loses identity.
(define (copy-let bs i body env written out)
  (if (> i (len bs))
      (let ((b (copy-code body env written)))
        (if (= (len out) 0) b (code2 "let" out b)))
      (let ((pair (get bs i)) (v (get pair 1)) (x (copy-code (get pair 2) env written)))
        (if (and (not (get written v))
                 (or (get SCALARS (kind x)) (= x "nil")
                     (and (= (kind x) "string") (get env x) (not (get written x)))))
            (copy-let bs (+ i 1) body (assoc env v x) written out)
            (copy-let bs (+ i 1) body (assoc env v v) written (conj out (tuple2 v x)))))))
