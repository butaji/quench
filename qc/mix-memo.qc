;; legacy: mutates
; mix-memo.qc: the program points of mix's residual program (part of mix-spec.qc's program).
; A program point is a memoized function and the static values of its call (its key). Its
; residual function is named by its contents: the function's name and the key's text, hashed, so
; one point has one name whatever order the points are reached in, and specializing one point is
; a function of the point alone (its definitions and the points it reaches, from a state of its
; own). The points are specialized in rounds (breadth first): each round every pending point, and
; the points no round reached before are the next round's.

; A static key as text: a value by its contents, a two-level node or function record by its name
; (mix-bta.qc's stamp). A string is its length and bytes, so no two values share a text.
(define (key-text v)
  (let ((k (kind v)))
    (cond ((= k "string") (.. "'" (len v) ":" v))
          ((= k "table") (or (get v "id") (.. "(" (items-text v 1 (+ (len v) 1)) ")")))
          ((= k "boolean") (if v "#t" "#f"))
          ((= k "nil") "nil")
          (else (.. "" v)))))

; Items t[i..j) as text, halved, so a key's text is made in time linear in its size and depth.
(define (items-text t i j)
  (cond ((>= i j) "")
        ((= j (+ i 1)) (key-text (get t i)))
        (else (let ((m (// (+ i j) 2))) (.. (items-text t i m) " " (items-text t m j))))))

; The residual name of program point (fname, key); pending (fname key name text) when this
; specialization reaches it first.
(define (memo-name fname key st)
  (let ((kt (.. fname " " (key-text key))))
    (let ((name (.. (get st "prefix") "%" (hash36 kt))))
      (if (not (get (get st "reached") name))
          (do (put! (get st "reached") name #t)
              (push (get st "pending") (list fname key name kt))))
      name)))

; A pending program point: its function found among the memoized ones by name, so the function
; is static where the name is not (the trick, JGS 1993 section 4.8.3).
(define (spec-pending fns p st)
  (let ((i 1))
    (while (<= i (len fns))
      (if (= (get p 1) (get (get fns i) F-NAME)) (spec-fn (get fns i) (get p 2) (get p 3) st))
      (set! i (+ i 1)))))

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
      (conj (spec-rounds (get ann 2) prefix (list) (table) (list) 1 (list (list (list) (get st "pending")))) entry))))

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
      (spec-rounds fns prefix pending seen defs (+ i 1) (conj done (spec-entry fns prefix (get pending i))))))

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
        (cond ((not (get seen (get p 3))) (reached-from ps (+ j 1) (assoc seen (get p 3) (get p 4)) (conj next p)))
              ((= (get seen (get p 3)) (get p 4)) (reached-from ps (+ j 1) seen next))
              (else (fail (.. "mix: two program points are named " (get p 3))))))))

(define (defs-of done i defs)
  (if (> i (len done)) defs (defs-of done (+ i 1) (concat-lists defs (get (get done i) 1) 1))))

(define (concat-lists a b j) (if (> j (len b)) a (concat-lists (conj a (get b j)) b (+ j 1))))
