; mix-arity.qc: arity raising of a residual program (Romanenko 1990), applied to the compilers
; and the compiler generator the projections make (mix/project.rs), whose static evaluation
; passes environments as tuples. A tuple is a fresh table of known size: (list a...), (table),
; or a (table) filled at 1..n in order and returned. A variable (a parameter or a let) that
; holds only tuples and is only read at a constant index or passed on to a variable of the same
; kind becomes one variable per component, so its tuples are never built and never read back
; with get. A function some code names other than by calling it at its arity keeps its
; parameters, and so does the entry.

; Residual program `prog` (definitions, then the entry's name) with its tuples raised, then its
; functions called once inlined (mix-inline.qc).
(define (arity-raise prog)
  (let ((entry (get prog (len prog))))
    (conj (inline-single (ar-raised (items-before prog 1 (len prog) (list)) entry) entry) entry)))

(define (ar-raised defs entry)
  (let ((sigs (ar-signatures defs 1 (table))))
    (ar-raise-defs defs 1 sigs (ar-settle (ar-uses defs 1 sigs (if (get sigs entry) (list entry (get sigs entry) #f) #f))) (list))))

(define (ar-def? d) (= (get d 1) "define"))
(define (ar-key f v) (.. f " " v))

; Name -> signature of each definition but one of varargs.
(define (ar-signatures defs i sigs)
  (if (> i (len defs))
      sigs
      (let ((d (get defs i)))
        (ar-signatures defs (+ i 1)
                       (if (and (ar-def? d) (not (ar-mentions-var? (get d 2) "..."))) (assoc sigs (get (get d 2) 1) (get d 2)) sigs)))))

; ---- tuples ----

; The components of tuple c, or #f.
(define (ar-tuple-items c)
  (cond ((not (= (kind c) "table")) #f)
        ((= (get c 1) "list") (ar-items-from c 2 (tuple0)))
        ((and (= (get c 1) "table") (= (len c) 1)) (tuple0))
        ((ar-filled? c) (ar-filled-items (get c 3) 2 (tuple0)))
        (else #f)))

; (let ((t (table))) (do (put! t 1 a1) ... (put! t n an) t)), no component reading t.
(define (ar-filled? c)
  (and (= (get c 1) "let") (= (len c) 3) (= (len (get c 2)) 1)
       (let ((t (get (get (get c 2) 1) 1)) (init (get (get (get c 2) 1) 2)) (b (get c 3)))
         (and (= (kind init) "table") (= (get init 1) "table") (= (len init) 1)
              (= (kind b) "table") (= (get b 1) "do") (= (get b (len b)) t)
              (ar-puts? b t 2)))))

(define (ar-puts? b t i)
  (or (= i (len b))
      (let ((p (get b i)))
        (and (= (kind p) "table") (= (len p) 4) (= (get p 1) "put!") (= (get p 2) t) (= (get p 3) (- i 1))
             (not (ar-mentions-var? (get p 4) t)) (ar-puts? b t (+ i 1))))))

(define (ar-filled-items b i out) (if (>= i (len b)) out (ar-filled-items b (+ i 1) (conj out (get (get b i) 4)))))

(define (ar-mentions-var? c v)
  (cond ((= c v) #t)
        ((or (not (= (kind c) "table")) (= (get c 1) "quote")) #f)
        (else (ar-mentions-from? c 1 v))))

(define (ar-mentions-from? c i v) (and (<= i (len c)) (or (ar-mentions-var? (get c i) v) (ar-mentions-from? c (+ i 1) v))))

(define (ar-items-from c i out) (if (> i (len c)) out (ar-items-from c (+ i 1) (conj out (get c i)))))

; A single-binding let whose value is a tuple, itself no filled table: (variable, tuple), or #f.
(define (ar-tuple-let c)
  (and (= (kind c) "table") (= (get c 1) "let") (= (len c) 3) (= (kind (get c 2)) "table") (= (len (get c 2)) 1)
       (not (ar-filled? c))
       (ar-init? (get (get (get c 2) 1) 2))
       (get (get c 2) 1)))

; Whether c can initialize a tuple: a tuple, or a candidate's tuple with one component replaced.
(define (ar-init? c) (or (ar-tuple-items c) (ar-assoc-var c)))

; (assoc v K x), variable v's tuple with component K (a constant) replaced or added: (v K x), or #f.
(define (ar-assoc-var c)
  (and (= (kind c) "table") (= (get c 1) "assoc") (= (len c) 4) (= (kind (get c 2)) "string")
       (= (kind (get c 3)) "int") (> (get c 3) 0)
       (list (get c 2) (get c 3) (get c 4))))

; The call c of a defined function at its arity, its signature; #f for any other code.
(define (ar-call-sig c sigs)
  (and (= (kind (get c 1)) "string")
       (let ((sig (get sigs (get c 1)))) (and sig (= (len sig) (len c)) sig))))

; ---- uses: one walk records how each candidate is used, then each class settles ----

; The candidates' uses, a chain of (key fact rest), latest first. A candidate is a parameter or a
; tuple let, keyed by its function's name and its own. A fact is the components one use needs
; (an int), #t for a use that refutes the candidate, the key of a candidate it is passed to or
; from, which shares its class, or, keyed by a function's name, the signature of a function named
; otherwise than in a call at its arity, whose parameters it refutes.
(define (ar-uses defs i sigs ev)
  (if (> i (len defs))
      ev
      (let ((d (get defs i)))
        (ar-uses defs (+ i 1) sigs
                 (if (ar-def? d) (ar-collect (get d 3) (get (get d 2) 1) sigs (ar-params d sigs) ev) (ar-collect d #f sigs (table) ev))))))

; Definition d's parameters as candidates, by name, if it has a signature.
(define (ar-params d sigs)
  (if (get sigs (get (get d 2) 1)) (ar-params-from (get d 2) 2 (table)) (table)))

(define (ar-params-from sig j cand) (if (> j (len sig)) cand (ar-params-from sig (+ j 1) (assoc cand (get sig j) #t))))

; The uses code c of function f adds, cand its candidates in scope: a candidate variable read
; otherwise than at a constant index is refuted; one passed to a parameter shares its class; a
; parameter passed something but a tuple or a candidate variable is refuted.
(define (ar-collect c f sigs cand ev)
  (cond ((= (kind c) "string") (cond ((get cand c) (list (ar-key f c) #t ev)) ((get sigs c) (list c (get sigs c) ev)) (else ev)))
        ((or (not (= (kind c) "table")) (= (get c 1) "quote")) ev)
        ((and (= (get c 1) "get") (ar-read? c)) (if (get cand (get c 2)) (list (ar-key f (get c 2)) (get c 3) ev) ev))
        ((and (= (get c 1) "let") (ar-tuple-let c)) (ar-collect-let c (ar-tuple-let c) f sigs cand ev))
        ((and (get sigs (get c 1)) (ar-call-sig c sigs)) (ar-collect-args c 2 (ar-call-sig c sigs) f sigs cand ev))
        (else (ar-collect-from c 1 f sigs cand ev))))

; Tuple let c binding b: the tuple, then the body with b's variable a candidate.
(define (ar-collect-let c b f sigs cand ev)
  (ar-collect (get c 3) f sigs (assoc cand (get b 1) #t) (ar-collect-init (get b 2) (ar-key f (get b 1)) f sigs cand ev)))

; The uses of tuple initializer t for candidate key k: a replaced component's tuple shares the
; class of the candidate it replaces in, and needs the component.
(define (ar-collect-init t k f sigs cand ev)
  (let ((a (ar-assoc-var t)))
    (cond ((not a) (ar-collect-tuple t k f sigs cand ev))
          ((get cand (get a 1)) (ar-collect (get a 3) f sigs cand (list k (get a 2) (list k (ar-key f (get a 1)) ev))))
          (else (ar-collect (get a 3) f sigs cand (list k #t ev))))))

; (get v K): a read of variable v at a constant index K.
(define (ar-read? c)
  (and (= (get c 1) "get") (= (len c) 3) (= (kind (get c 2)) "string") (= (kind (get c 3)) "int") (> (get c 3) 0)))

(define (ar-collect-from c i f sigs cand ev)
  (if (> i (len c)) ev (ar-collect-from c (+ i 1) f sigs cand (ar-collect (get c i) f sigs cand ev))))

; Tuple t's components, and its size for candidate key k.
(define (ar-collect-tuple t k f sigs cand ev)
  (let ((items (ar-tuple-items t))) (ar-collect-from items 1 f sigs cand (list k (len items) ev))))

(define (ar-collect-args c i sig f sigs cand ev)
  (if (> i (len c))
      ev
      (ar-collect-args c (+ i 1) sig f sigs cand (ar-collect-arg (get c i) (ar-key (get c 1) (get sig i)) f sigs cand ev))))

(define (ar-collect-arg a p f sigs cand ev)
  (cond ((ar-init? a) (ar-collect-init a p f sigs cand ev))
        ((not (and (= (kind a) "string") (get cand a))) (ar-collect a f sigs cand (list p #t ev)))
        ((= p (ar-key f a)) ev)
        (else (list p (ar-key f a) ev))))

; Each class's root by key, and each root's fact: #t if a use refutes the class, else the most
; components a use needs.
(define (ar-settle ev)
  (let ((root (let ((adj (ar-links ev (table)))) (ar-classes adj (next adj) (table)))))
    (list root (ar-class-facts ev root (table)))))

; Key -> the keys it shares a class with directly.
(define (ar-links ev adj)
  (cond ((not ev) adj)
        ((= (kind (get ev 2)) "string") (ar-links (get ev 3) (ar-link (ar-link adj (get ev 1) (get ev 2)) (get ev 2) (get ev 1))))
        (else (ar-links (get ev 3) adj))))

(define (ar-link adj a b) (assoc adj a (conj (or (get adj a) (list)) b)))

; Key -> its class's root, for each linked key (any other is its own root).
(define (ar-classes adj k root) (if k (ar-classes adj (next adj k) (ar-visit adj k k root)) root))

(define (ar-visit adj k r root) (if (get root k) root (ar-visit-each adj (get adj k) 1 r (assoc root k r))))

(define (ar-visit-each adj ks i r root) (if (> i (len ks)) root (ar-visit-each adj ks (+ i 1) r (ar-visit adj (get ks i) r root))))

(define (ar-class-facts ev root facts)
  (cond ((not ev) facts)
        ((= (kind (get ev 2)) "string") (ar-class-facts (get ev 3) root facts))
        ((= (kind (get ev 2)) "table") (ar-class-facts (get ev 3) root (ar-refute-params (get ev 2) 2 root facts)))
        (else (ar-class-facts (get ev 3) root (ar-fact facts (or (get root (get ev 1)) (get ev 1)) (get ev 2))))))

(define (ar-fact facts k x)
  (let ((y (ar-combine (get facts k) x))) (if (= y (get facts k)) facts (assoc facts k y))))

(define (ar-refute-params sig j root facts)
  (if (> j (len sig))
      facts
      (ar-refute-params sig (+ j 1) root (let ((k (ar-key (get sig 1) (get sig j)))) (ar-fact facts (or (get root k) k) #t)))))

(define (ar-combine a b) (cond ((or (= a #t) (= b #t)) #t) ((and a (> a b)) a) (else b)))

; The width of candidate key k under settled classes s: its components, or #f when refuted.
(define (ar-width s k)
  (let ((x (get (get s 2) (or (get (get s 1) k) k)))) (and (not (= x #t)) (or x 0))))

; ---- the raised program ----

; Variable v's components: v_1 .. v_n.
(define (ar-parts v n i out) (if (> i n) out (ar-parts v n (+ i 1) (conj out (.. v "_" i)))))

; The width of variable v of function f, cand its candidates in scope: #f unless raised.
(define (ar-local f cand s v) (and (get cand v) (ar-width s (ar-key f v))))

(define (ar-raise-defs defs i sigs s out)
  (if (> i (len defs))
      out
      (let ((d (get defs i)))
        (ar-raise-defs defs (+ i 1) sigs s
                    (conj out (if (ar-def? d)
                                  (let ((f (get (get d 2) 1)) (cand (ar-params d sigs)))
                                    (code2 "define" (ar-raise-sig (get d 2) 2 f cand s (tuple1 f)) (ar-raise (get d 3) f sigs cand s)))
                                  d))))))

(define (ar-raise-sig sig j f cand s out)
  (if (> j (len sig))
      out
      (ar-raise-sig sig (+ j 1) f cand s (ar-spread out (get sig j) (ar-local f cand s (get sig j))))))

; `out` with variable v, or its w components when it is raised.
(define (ar-spread out v w) (if w (ar-concat-into out (ar-parts v w 1 (tuple0)) 1) (conj out v)))

(define (ar-concat-into out xs i) (if (> i (len xs)) out (ar-concat-into (conj out (get xs i)) xs (+ i 1))))

; Tuple t's components, raised, padded with nil to m.
(define (ar-padded t m f sigs cand s out i)
  (if (> i m) out (ar-padded t m f sigs cand s (conj out (if (<= i (len t)) (ar-raise (get t i) f sigs cand s) "nil")) (+ i 1))))

(define (ar-raise c f sigs cand s)
  (cond ((or (not (= (kind c) "table")) (= (get c 1) "quote")) c)
        ((and (= (get c 1) "get") (ar-read? c) (ar-local f cand s (get c 2)))
         (if (<= (get c 3) (ar-local f cand s (get c 2))) (.. (get c 2) "_" (get c 3)) "nil"))
        ((and (= (get c 1) "let") (ar-tuple-let c))
         (let ((b (ar-tuple-let c))) (ar-raise-let c (get b 1) (get b 2) f sigs (assoc cand (get b 1) #t) s)))
        ((and (get sigs (get c 1)) (ar-call-sig c sigs)) (ar-raise-args c 2 (ar-call-sig c sigs) f sigs cand s (code-open (get c 1))))
        (else (ar-raise-from c 1 f sigs cand s))))

; Tuple let c of v to initializer t, v's components bound in turn when it is raised.
(define (ar-raise-let c v t f sigs cand s)
  (let ((w (ar-local f cand s v)))
    (if w
        (ar-let-parts (ar-parts v w 1 (tuple0)) (ar-init-parts t w f sigs cand s) (ar-raise (get c 3) f sigs cand s) 1)
        (ar-raise-from c 1 f sigs cand s))))

; Initializer t's w components, raised: a tuple's, padded, or the replaced candidate's own with
; its component replaced (one class, so its width is w).
(define (ar-init-parts t w f sigs cand s)
  (let ((a (ar-assoc-var t)))
    (if a
        (ar-replaced (ar-parts (get a 1) w 1 (tuple0)) (get a 2) (ar-raise (get a 3) f sigs cand s) 1 (tuple0))
        (ar-padded (ar-tuple-items t) w f sigs cand s (tuple0) 1))))

(define (ar-replaced vs k x i out) (if (> i (len vs)) out (ar-replaced vs k x (+ i 1) (conj out (if (= i k) x (get vs i))))))

; Code c's items from i raised: c itself while none changes.
(define (ar-raise-from c i f sigs cand s)
  (if (> i (len c))
      c
      (let ((r (ar-raise (get c i) f sigs cand s)))
        (if (= r (get c i))
            (ar-raise-from c (+ i 1) f sigs cand s)
            (ar-raise-rest c (+ i 1) f sigs cand s (conj (items-before c 1 i (tuple0)) r))))))

(define (ar-raise-rest c i f sigs cand s out)
  (if (> i (len c)) out (ar-raise-rest c (+ i 1) f sigs cand s (conj out (ar-raise (get c i) f sigs cand s)))))

; (let ((v_i c_i)) ...) nested in order around body.
(define (ar-let-parts vs cs body i)
  (if (> i (len vs)) body (code2 "let" (tuple1 (tuple2 (get vs i) (get cs i))) (ar-let-parts vs cs body (+ i 1)))))

(define (ar-raise-args c i sig f sigs cand s out)
  (if (> i (len c))
      out
      (ar-raise-args c (+ i 1) sig f sigs cand s (ar-raise-arg out (get c i) (ar-width s (ar-key (get c 1) (get sig i))) f sigs cand s))))

; Argument a for a parameter of w components, or none when it is not raised.
(define (ar-raise-arg out a w f sigs cand s)
  (let ((t (and w (ar-init? a))))
    (cond ((not w) (conj out (ar-raise a f sigs cand s)))
          (t (ar-concat-into out (ar-init-parts a w f sigs cand s) 1))
          (else (ar-concat-into out (ar-parts a w 1 (tuple0)) 1)))))
