; slow.qc: the rules by which qx refuses to build slow QC (qc/kernel/LAWS.md). (slow-check FORMS) takes
; a program's top-level forms, quoted, and returns its violations, each a list (FUNCTION RULE WHAT FIX);
; () when the program passes. A rule reads only the program's text, so it costs one walk of it.
;
; A list walk is a function that calls itself on (%cdr P) for its parameter P. A search walk allocates
; nothing (len, nth, mem?, assq: it measures or finds); a copy walk rebuilds P cell by cell,
; (%cons (%car P) (SELF .. (%cdr P) ..)) (app, snoc). A loop is a function that calls itself.
; Rule quadratic: a loop must not search a list it passes on unchanged to its next pass (the search is
; the same every pass), nor pass on a copy walk of its own parameter (appending at the end of an
; accumulator).

(define (pair? x) (%eq? (%kind x) (quote list)))
(define (sym? x) (%eq? (%kind x) (quote sym)))
(define (mem? x xs) (if (%null? xs) #f (if (%eq? x (%car xs)) #t (mem? x (%cdr xs)))))
(define (cat xs ys) (if (%null? xs) ys (%cons (%car xs) (cat (%cdr xs) ys))))

; ---- the program's functions: (NAME PARAMS BODY) of each (define (NAME PARAM...) BODY...)
(define (fn-def? f) (if (pair? f) (if (%eq? (%car f) (quote define)) (pair? (%car (%cdr f))) #f) #f))
(define (defs forms acc)
  (cond ((%null? forms) acc)
        ((fn-def? (%car forms))
         (let ((head (%car (%cdr (%car forms)))))
           (defs (%cdr forms) (%cons (list (%car head) (%cdr head) (%cdr (%cdr (%car forms)))) acc))))
        (else (defs (%cdr forms) acc))))
(define (def-name d) (%car d))
(define (def-params d) (%car (%cdr d)))
(define (def-body d) (%car (%cdr (%cdr d))))

; ---- the calls of NAME in a body, not inside quoted data: each the list of its arguments
(define (calls-of name e acc)
  (cond ((not-code? e) acc)
        ((%eq? (%car e) name) (calls-in name (%cdr e) (%cons (%cdr e) acc)))
        (else (calls-in name e acc))))
(define (calls-in name es acc)
  (if (pair? es) (calls-in name (%cdr es) (calls-of name (%car es) acc)) acc))
(define (not-code? e)
  (if (pair? e) (if (%eq? (%car e) (quote quote)) #t (%eq? (%car e) (quote quasiquote))) #t))

; ---- every call in a body: (HEAD ARGS) for each application of a symbol head
(define (apps e acc)
  (cond ((not-code? e) acc)
        ((sym? (%car e)) (apps-in (%cdr e) (%cons e acc)))
        (else (apps-in e acc))))
(define (apps-in es acc) (if (pair? es) (apps-in (%cdr es) (apps (%car es) acc)) acc))

; ---- the positions a function walks: i where some call of itself passes (%cdr Pi) as argument i
(define (walked d)
  (let ((self (calls-in (def-name d) (def-body d) (quote ()))))
    (walked-at (def-params d) 0 self (quote ()))))
(define (walked-at ps i self acc)
  (cond ((not (pair? ps)) acc)
        ((cdr-passed? (%car ps) i self) (walked-at (%cdr ps) (%add i 1) self (%cons i acc)))
        (else (walked-at (%cdr ps) (%add i 1) self acc))))
(define (cdr-passed? p i calls)
  (cond ((%null? calls) #f)
        ((cdr-of? p (arg-at (%car calls) i)) #t)
        (else (cdr-passed? p i (%cdr calls)))))
(define (cdr-of? p a) (if (pair? a) (if (%eq? (%car a) (quote %cdr)) (if (pair? (%cdr a)) (%eq? (%car (%cdr a)) p) #f) #f) #f))
(define (not x) (if x #f #t))
(define (arg-at args i) (cond ((not (pair? args)) 0) ((%eq i 0) (%car args)) (else (arg-at (%cdr args) (%sub i 1)))))

; ---- the walks of the program: (NAME POSITIONS KIND) for each function that walks a parameter, KIND
; search, copy or other
(define (walks ds acc)
  (if (%null? ds) acc
      (let ((w (walked (%car ds))))
        (walks (%cdr ds) (if (%null? w) acc (%cons (list (def-name (%car ds)) w (walk-kind (%car ds) w)) acc))))))
(define (walk-entry name ws) (cond ((%null? ws) (quote ())) ((%eq? (%car (%car ws)) name) (%car ws)) (else (walk-entry name (%cdr ws)))))
(define (walk-of name ws) (let ((w (walk-entry name ws))) (if (%null? w) w (%car (%cdr w)))))
(define (walk-is? name kind ws) (let ((w (walk-entry name ws))) (if (%null? w) #f (%eq? (%car (%cdr (%cdr w))) kind))))
(define ALLOCATING (quote (%cons %alloc list quasiquote %symcat %symbytes %bytes-new)))
(define (walk-kind d w)
  (cond ((allocates? (def-body d)) (if (copies? d (arg-at (def-params d) (%car w))) (quote copy) (quote other)))
        (else (quote search))))
(define (allocates? body) (some-head? ALLOCATING (apps-in body (quote ()))))
(define (some-head? heads as) (cond ((%null? as) #f) ((mem? (%car (%car as)) heads) #t) (else (some-head? heads (%cdr as)))))
; d copies its parameter p: some (%cons (%car p) (SELF ...)) in its body
(define (copies? d p) (copy-cons? d p (calls-in (quote %cons) (def-body d) (quote ()))))
(define (copy-cons? d p conses)
  (cond ((%null? conses) #f)
        ((if (car-of? p (arg-at (%car conses) 0)) (self-call? d (arg-at (%car conses) 1)) #f) #t)
        (else (copy-cons? d p (%cdr conses)))))
(define (car-of? p a) (if (pair? a) (if (%eq? (%car a) (quote %car)) (if (pair? (%cdr a)) (%eq? (%car (%cdr a)) p) #f) #f) #f))
(define (self-call? d a) (if (pair? a) (%eq? (%car a) (def-name d)) #f))

; ---- rule quadratic
; the parameters a loop passes on unchanged in every call of itself
(define (kept ps i self acc)
  (cond ((not (pair? ps)) acc)
        ((all-pass? (%car ps) i self) (kept (%cdr ps) (%add i 1) self (%cons (%car ps) acc)))
        (else (kept (%cdr ps) (%add i 1) self acc))))
(define (all-pass? p i calls) (cond ((%null? calls) #t) ((%eq? (arg-at (%car calls) i) p) (all-pass? p i (%cdr calls))) (else #f)))

; the walked arguments of a call (HEAD ARG...) to a walk: the arguments at the walk's positions
(define (walked-args app ws) (walked-args-at (%cdr app) (walk-of (%car app) ws)))
(define (walked-args-at args is) (if (%null? is) (quote ()) (%cons (arg-at args (%car is)) (walked-args-at args (%cdr is)))))

(define (loop-violations d ws)
  (let ((self (calls-in (def-name d) (def-body d) (quote ()))))
    (if (%null? self) (quote ())
        (cat (kept-walks d ws (kept (def-params d) 0 self (quote ())))
             (rebuilds d ws (def-params d) 0 self)))))

; a walk of a list the loop passes on unchanged
(define (kept-walks d ws keep) (kept-walks-in d ws keep (apps-in (def-body d) (quote ()))))
(define (kept-walks-in d ws keep as)
  (cond ((%null? as) (quote ()))
        ((not (walk-is? (%car (%car as)) (quote search) ws)) (kept-walks-in d ws keep (%cdr as)))
        ((%eq? (%car (%car as)) (def-name d)) (kept-walks-in d ws keep (%cdr as)))
        (else (cat (kept-hits d (%car as) (walked-args (%car as) ws) keep) (kept-walks-in d ws keep (%cdr as))))))
(define (kept-hits d app args keep)
  (cond ((%null? args) (quote ()))
        ((if (sym? (%car args)) (mem? (%car args) keep) #f)
         (%cons (list (def-name d) (quote quadratic)
                      (list (%car app) (quote searches) (%car args) (quote "in every pass, and the loop passes it on unchanged"))
                      (quote "search it once before the loop and pass on what you need (its length, the element), or keep it in a block or table"))
                (kept-hits d app (%cdr args) keep)))
        (else (kept-hits d app (%cdr args) keep))))

; a parameter rebuilt by walking it: argument i of a call of itself is a walk of parameter i
(define (rebuilds d ws ps i self)
  (cond ((not (pair? ps)) (quote ()))
        ((rebuilt? (%car ps) i self ws)
         (%cons (list (def-name d) (quote quadratic)
                      (list (quote "copies") (%car ps) (quote "to append to it in every pass"))
                      (quote "cons onto the front and reverse once at the end, or build it in a block"))
                (rebuilds d ws (%cdr ps) (%add i 1) self)))
        (else (rebuilds d ws (%cdr ps) (%add i 1) self))))
(define (rebuilt? p i calls ws)
  (cond ((%null? calls) #f)
        ((walk-of-param? p (arg-at (%car calls) i) ws) #t)
        (else (rebuilt? p i (%cdr calls) ws))))
(define (walk-of-param? p a ws)
  (if (pair? a) (if (walk-is? (%car a) (quote copy) ws) (mem? p (walked-args a ws)) #f) #f))

; ---- the check
(define (check-defs ds all ws) (if (%null? ds) (quote ()) (cat (loop-violations (%car ds) ws) (check-defs (%cdr ds) all ws))))
(define (slow-check forms)
  (let ((ds (defs forms (quote ()))))
    (check-defs ds ds (walks ds (quote ())))))
