;; legacy: mutates
; mix-memo.qc: the program points of mix's residual program (part of mix-spec.qc's program).
; A program point is a memoized function and the static values of its call (its key). Its
; residual function is named by its contents: the function's name and the key, hashed, so
; one point has one name whatever order the points are reached in, and specializing one point is
; a function of the point alone (its definitions and the points it reaches, from a state of its
; own). The points are specialized in rounds (breadth first): each round every pending point, and
; the points no round reached before are the next round's.

; Program point (fname, key) as a value: the function's name and the static values of the call.
; Its name is its structure hashed (`hash36`), never its text; pending (fname key name point)
; when this specialization reaches it first.
(define (memo-name fname key st)
  (let ((point (list fname key)))
    (let ((name (.. (get st "prefix") "%" (hash36 point))))
      (if (not (get (get st "reached") name))
          (do (put! (get st "reached") name #t)
              (push (get st "pending") (list fname key name point))))
      name)))

; Whether two points are one: values equal, or lists (no two-level node) equal item by item.
(define (same-point? a b)
  (or (= a b)
      (and (= (kind a) "table") (= (kind b) "table") (not (get a "id")) (not (get b "id"))
           (= (len a) (len b)) (same-items? a b 1))))

(define (same-items? a b i)
  (or (> i (len a)) (and (same-point? (get a i) (get b i)) (same-items? a b (+ i 1)))))

; A pending program point: its function found among the memoized ones by name, so the function
; is static where the name is not (the trick, JGS 1993 section 4.8.3).
(define (spec-pending fns p st) (spec-pending-from fns p st 1))

(define (spec-pending-from fns p st i)
  (if (<= i (len fns))
      (do (if (= (get p 1) (get (get fns i) F-NAME)) (spec-fn (get fns i) (get p 2) (get p 3) st))
          (spec-pending-from fns p st (+ i 1)))))

; Program point p specialized: (its definitions, the points it reaches).
(define (spec-entry fns prefix p)
  (let ((st (new-state prefix)))
    (spec-pending fns p st)
    (list (get st "defs") (get st "pending"))))

; The residual program of the two-level program `ann` (entry record, memoized records) for the
; entry's static arguments `svals`: definitions, then the entry's name.
(define (specialize ann svals prefix)
  (let ((st (new-state prefix)))
    (let ((entry (memo-name (get (get ann 1) F-NAME) svals st)))
      (conj (unfold-trivial (spec-rounds (get ann 2) prefix (list) (table) (list) 1 (list (list (list) (get st "pending")))) entry) entry))))

; Rounds until no point is pending: the definitions in the order their points were reached. A
; round specializes pending[i..] into `done`; then the points they reached that `seen` has not are
; the next round's. Every call is memoized, so the specialization of a point is residual once.
(define MEMOIZED '("spec-rounds"))

(define (spec-rounds fns prefix pending seen defs i done)
  (if (> i (len pending))
      (let ((next (reached done 1 seen (list))))
        (if (= (len (get next 1)) 0)
            (defs-of done 1 defs)
            (spec-rounds fns prefix (get next 1) (get next 2) (defs-of done 1 defs) 1 (list))))
      (do (push done (spec-entry fns prefix (get pending i)))
          (spec-rounds fns prefix pending seen defs (+ i 1) done))))

; The points the results `done` reached that `seen` has not: (those points, seen with them). Two
; points sharing a name share their text, or the hash collided.
(define (reached done i seen next)
  (if (> i (len done))
      (list next seen)
      (let ((r (reached-from (get (get done i) 2) 1 seen next)))
        (reached done (+ i 1) (get r 2) (get r 1)))))

(define (reached-from ps j seen next)
  (if (> j (len ps))
      (list next seen)
      (let ((p (get ps j)))
        (cond ((not (get seen (get p 3))) (do (put! seen (get p 3) (get p 4)) (push next p) (reached-from ps (+ j 1) seen next)))
              ((same-point? (get seen (get p 3)) (get p 4)) (reached-from ps (+ j 1) seen next))
              (else (fail (.. "mix: two program points are named " (get p 3))))))))

(define (defs-of done i defs)
  (if (> i (len done)) defs (defs-of done (+ i 1) (concat-lists defs (get (get done i) 1) 1))))

(define (concat-lists a b j) (if (> j (len b)) a (do (push a (get b j)) (concat-lists a b (+ j 1)))))

; ---- trivial residual functions, always unfolded ----

; A residual function is trivial when its body is a constant or one application of a primitive,
; global or residual function to its parameters (each at most once) and constants: a call of it is its body with
; the call's arguments in place of its parameters, when that evaluates them as the call does
; (every argument a constant or a variable, or each parameter used once and in order). The
; definitions `defs` (and dependencies) with those calls unfolded, and the trivial ones no code calls any more
; left out (never the entry).
(define (unfold-trivial defs entry)
  (let ((found (trivial-defs defs 1 (list))))
    (if (= (len found) 0)
        defs
        (let ((triv (by-name found 1 (table))))
          (let ((out (unfold-defs defs 1 triv (list))))
            (used-defs out 1 triv entry (body-names out 1 triv (table)) (list)))))))

(define (trivial-defs defs i found)
  (if (> i (len defs))
      found
      (let ((d (get defs i)))
        (trivial-defs defs (+ i 1) (if (and (= (get d 1) "define") (trivial? (get d 2) (get d 3))) (conj found d) found)))))

(define (by-name ds i m) (if (> i (len ds)) m (by-name ds (+ i 1) (assoc m (get (get (get ds i) 2) 1) (get ds i)))))

; Whether body `b` of a function of signature `sig` is trivial.
(define (trivial? sig b)
  (or (constant? b)
      (and (= (kind b) "table") (= (kind (get b 1)) "string") (not (get SPECIAL-FORMS (get b 1)))
           (not (param-index sig (get b 1) 2))
           (trivial-args? sig b 2 (table)))))

(define (trivial-args? sig b i used)
  (cond ((> i (len b)) #t)
        ((constant? (get b i)) (trivial-args? sig b (+ i 1) used))
        ((and (param-index sig (get b i) 2) (not (get used (get b i)))) (trivial-args? sig b (+ i 1) (assoc used (get b i) #t)))
        (else #f)))

; The position of parameter v in signature sig, from j; #f when it is none of them.
(define (param-index sig v j)
  (cond ((> j (len sig)) #f) ((= (get sig j) v) j) (else (param-index sig v (+ j 1)))))

(define (unfold-defs defs i triv out)
  (if (> i (len defs))
      out
      (let ((d (get defs i)))
        (unfold-defs defs (+ i 1) triv (conj out (unfold-def d triv))))))

(define (unfold-def d triv)
  (if (= (get d 1) "define")
      (let ((b (unfold-code (get d 3) triv)))
        (cond ((= b (get d 3)) d)
              ((get d 4) (code3 "define" (get d 2) b (get d 4)))
              (else (code2 "define" (get d 2) b))))
      (unfold-code d triv)))

; Code c with its calls of trivial functions unfolded, its arguments first; c itself, unbuilt,
; while nothing in it changes.
(define (unfold-code c triv)
  (if (or (not (= (kind c) "table")) (= (get c 1) "quote"))
      c
      (unfold-call (unfold-scan c 1 triv) triv)))

(define (unfold-scan c i triv)
  (if (> i (len c))
      c
      (let ((r (unfold-code (get c i) triv)))
        (if (= r (get c i))
            (unfold-scan c (+ i 1) triv)
            (unfold-items c (+ i 1) triv (conj (items-before c 1 i (tuple0)) r))))))

(define (items-before c j i out) (if (>= j i) out (items-before c (+ j 1) i (conj out (get c j)))))

(define (unfold-items c i triv out)
  (if (> i (len c)) out (unfold-items c (+ i 1) triv (conj out (unfold-code (get c i) triv)))))

(define (unfold-call c triv)
  (let ((d (and (= (kind (get c 1)) "string") (get triv (get c 1)))))
    (if (and d (= (len c) (len (get d 2))) (or (atoms? c 2) (in-order? (get d 2) (get d 3))))
        (substitute (get d 3) (get d 2) c)
        c)))

(define (atoms? c i)
  (or (> i (len c)) (and (or (constant? (get c i)) (= (kind (get c i)) "string")) (atoms? c (+ i 1)))))

; Whether body b reads every parameter of signature sig once and in order.
(define (in-order? sig b) (if (constant? b) (= (len sig) 1) (params-in-order? sig b 2 2)))

(define (params-in-order? sig b j i)
  (cond ((> i (len b)) (> j (len sig)))
        ((and (<= j (len sig)) (= (get b i) (get sig j))) (params-in-order? sig b (+ j 1) (+ i 1)))
        (else (params-in-order? sig b j (+ i 1)))))

; Body b with each parameter of sig replaced by the argument of call c in its place.
(define (substitute b sig c)
  (if (constant? b) b (substitute-items b sig c 1 (tuple0))))

(define (substitute-items b sig c i out)
  (if (> i (len b))
      out
      (let ((j (param-index sig (get b i) 2)))
        (substitute-items b sig c (+ i 1) (conj out (if j (get c j) (get b i)))))))

; The trivial functions the bodies of defs[i..] still name.
(define (body-names defs i triv names)
  (if (> i (len defs)) names (body-names defs (+ i 1) triv (code-names (form-code (get defs i)) 1 triv names))))

; A definition's body, or a top-level form (a dependency) itself.
(define (form-code d) (if (= (get d 1) "define") (get d 3) d))

; The trivial functions code c names, into `names`.
(define (code-names c i triv names)
  (cond ((= (kind c) "string") (if (get triv c) (assoc names c #t) names))
        ((not (= (kind c) "table")) names)
        ((> i (len c)) names)
        ((= (get c 1) "quote") names)
        (else (code-names c (+ i 1) triv (code-names (get c i) 1 triv names)))))

(define (used-defs defs i triv entry names out)
  (if (> i (len defs))
      out
      (let ((name (and (= (get (get defs i) 1) "define") (get (get (get defs i) 2) 1))))
        (used-defs defs (+ i 1) triv entry names
                   (if (and (get triv name) (not (= name entry)) (not (get names name))) out (conj out (get defs i)))))))
