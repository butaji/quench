; slow.qc: the rules by which qx refuses to build slow QC (qc/kernel/LAWS.md). (slow-check FORMS) takes
; a program's top-level forms (QC source, or a KQ term in a list), quoted, and returns its violations,
; each a list (FUNCTION RULE WHAT FIX); () when the program passes. Needs lib/table.qc.
;
; One walk of each function's body gives its summary; every rule is a row that reads summaries only, so
; a new rule adds a row and not a pass. A function is a (define (NAME PARAM...) BODY...) or a let binding
; (NAME (fn (PARAM...) BODY)) or a named let. A loop is a function that calls itself. A list walk calls itself on
; (%cdr P) for its parameter P; an append walk copies P cell by cell, (%cons (%car P) (SELF ..)), onto a
; tail that is a list when P ends (app, snoc); a search walk allocates nothing (len, nth, mem?, assq).

; ---- functions
(define (pair? x) (if (%null? x) #f (%eq? (%kind x) (quote list))))
(define (sym? x) (%eq? (%kind x) (quote sym)))
(define (not x) (if x #f #t))
(define (second x) (%car (%cdr x)))
(define (quoted? e) (if (pair? e) (case (%car e) ((quote quasiquote) #t) (else #f)) #t))
(define (fn-def? f) (if (pair? f) (if (%eq? (%car f) (quote define)) (pair? (second f)) #f) #f))
(define (fn-bind? b) (if (pair? b) (if (sym? (%car b)) (if (pair? (%cdr b)) (fn-form? (second b)) #f) #f) #f))
(define (fn-form? e) (if (pair? e) (if (%eq? (%car e) (quote fn)) (pair? (%cdr e)) #f) #f))

; every function of the forms es, consed onto acc: (NAME PARAMS BODY), BODY a list of expressions
(define (fns-in es acc) (if (pair? es) (fns-in (%cdr es) (fns-of (%car es) acc)) acc))
(define (fns-of e acc)
  (cond ((quoted? e) acc)
        ((fn-def? e) (fns-in (%cdr (%cdr e)) (%cons (list (%car (second e)) (%cdr (second e)) (%cdr (%cdr e))) acc)))
        ((%eq? (%car e) (quote let))
         (if (sym? (second e))
             (fns-in (%cdr e) (%cons (list (second e) (map car-of (arg-of (%cdr e) 1)) (%cdr (%cdr (%cdr e)))) acc))
             (fns-in (%cdr e) (let-fns (second e) acc))))
        (else (fns-in e acc))))
(define (car-of b) (if (pair? b) (%car b) b))
(define (let-fns bs acc)
  (cond ((not (pair? bs)) acc)
        ((fn-bind? (%car bs))
         (let ((b (%car bs))) (let-fns (%cdr bs) (%cons (list (%car b) (second (second b)) (%cdr (%cdr (second b)))) acc))))
        (else (let-fns (%cdr bs) acc))))

; ---- summaries: one walk of a body. A summary is a block: name, params, the argument lists of its calls
; of itself, its applications (HEAD ARG...), its branches (TEST THEN) of if and cond
(define (S-NAME) 0)
(define (S-PARAMS) 1)
(define (S-SELF) 2)
(define (S-APPS) 3)
(define (S-TESTS) 4)
(define (S-WORDS) 5)
(define (summary f)
  (let ((s (%alloc (S-WORDS))))
    (begin (%store s (S-NAME) (%car f)) (%store s (S-PARAMS) (second f))
           (%store s (S-SELF) (quote ())) (%store s (S-APPS) (quote ())) (%store s (S-TESTS) (quote ()))
           (scan-all (%car (%cdr (%cdr f))) s) s)))
(define (push! s slot x) (%store s slot (%cons x (%load s slot))))
(define (scan-all es s) (if (pair? es) (begin (scan (%car es) s) (scan-all (%cdr es) s)) s))
(define (scan e s)
  (if (quoted? e) s
      (begin (if (sym? (%car e)) (note-app e s) s) (scan-all e s))))
(define (note-app e s)
  (begin (push! s (S-APPS) e)
         (if (%eq? (%car e) (%load s (S-NAME))) (push! s (S-SELF) (%cdr e)) s)
         (cond ((%eq? (%car e) (quote if)) (push! s (S-TESTS) (%cdr e)))
               ((%eq? (%car e) (quote cond)) (scan-clauses (%cdr e) s))
               (else s))))
(define (scan-clauses cs s) (if (pair? cs) (begin (if (pair? (%car cs)) (push! s (S-TESTS) (%car cs)) s) (scan-clauses (%cdr cs) s)) s))

; ---- walks: name -> (POSITIONS KIND), KIND append, search or other
(define (arg-of args i) (cond ((not (pair? args)) 0) ((%eq i 0) (%car args)) (else (arg-of (%cdr args) (%sub i 1)))))
(define (op-of? op p a) (if (pair? a) (if (%eq? (%car a) op) (if (pair? (%cdr a)) (%eq? (second a) p) #f) #f) #f))
(define (some? f xs) (cond ((%null? xs) #f) ((f (%car xs)) #t) (else (some? f (%cdr xs)))))
(define (walked s)
  (let go ((ps (%load s (S-PARAMS))) (i 0) (acc (quote ())))
    (cond ((not (pair? ps)) acc)
          ((some? (fn (args) (op-of? (quote %cdr) (%car ps) (arg-of args i))) (%load s (S-SELF))) (go (%cdr ps) (%add i 1) (%cons i acc)))
          (else (go (%cdr ps) (%add i 1) acc)))))
(define (ALLOCATING) (tbl-set-of (quote (%cons %alloc list quasiquote %symcat %symbytes %bytes-new fn))))
(define (walk-kind s at alloc)
  (let ((p (arg-of (%load s (S-PARAMS)) (%car at))))
    (cond ((appends? s p) (quote append))
          ((some? (fn (a) (tbl-has? alloc (%car a))) (%load s (S-APPS))) (quote other))
          (else (quote search)))))
(define (appends? s p)
  (if (some? (fn (a) (copy-cons? s p a)) (%load s (S-APPS)))
      (some? (fn (t) (if (op-of? (quote %null?) p (%car t)) (list-tail? p (arg-of (%cdr t) 0)) #f)) (%load s (S-TESTS)))
      #f))
(define (copy-cons? s p a)
  (if (%eq? (%car a) (quote %cons))
      (if (op-of? (quote %car) p (arg-of (%cdr a) 0)) (self-app? s (arg-of (%cdr a) 1)) #f)
      #f))
(define (self-app? s a) (if (pair? a) (%eq? (%car a) (%load s (S-NAME))) #f))
(define (list-tail? p a)
  (cond ((sym? a) (not (%eq? a p)))
        ((pair? a) (case (%car a) ((%cons list list1) #t) (else #f)))
        (else #f)))
(define (walks ss)
  (let ((t (tbl-new 0)) (alloc (ALLOCATING)))
    (let go ((ss ss))
      (if (%null? ss) t
          (let ((at (walked (%car ss))))
            (begin (walk-put! t (%load (%car ss) (S-NAME)) (if (%null? at) (AMBIGUOUS) (list at (walk-kind (%car ss) at alloc))))
                   (go (%cdr ss))))))))
; a name that several functions have (named lets called loop) is no walk: which one a call means is not
; read here
(define (AMBIGUOUS) (list (quote ()) (quote other)))
(define (walk-put! t name w) (tbl-put! t name (if (tbl-has? t name) (AMBIGUOUS) w)))
; the arguments of the application a at the positions its head walks, when the head is a walk of kind
(define (walked-args a kind ws)
  (let ((w (tbl-get ws (%car a) #f)))
    (if (if w (%eq? (second w) kind) #f) (map (fn (i) (arg-of (%cdr a) i)) (%car w)) (quote ()))))

; ---- rule rows: each (s ws) -> violations of the function of summary s
(define (violation s rule what fix) (list (%load s (S-NAME)) rule what fix))
; append-in-loop: argument i of a call of itself is an append walk of its own parameter i
(define (append-in-loop s ws)
  (let go ((ps (%load s (S-PARAMS))) (i 0) (acc (quote ())))
    (cond ((not (pair? ps)) acc)
          ((some? (fn (args) (appended? (%car ps) (arg-of args i) ws)) (%load s (S-SELF)))
           (go (%cdr ps) (%add i 1)
               (%cons (violation s (quote append-in-loop) (list (quote "copies") (%car ps) (quote "to append to its end in every pass, which is quadratic"))
                                 (quote "cons onto the front and reverse once at the end, or build it in a block"))
                      acc)))
          (else (go (%cdr ps) (%add i 1) acc)))))
(define (appended? p a ws) (if (pair? a) (if (sym? (%car a)) (some? (fn (x) (%eq? x p)) (walked-args a (quote append) ws)) #f) #f))

(define (RULES) (list append-in-loop))

; ---- the check
(define (map f xs) (if (%null? xs) (quote ()) (%cons (f (%car xs)) (map f (%cdr xs)))))
(define (rev xs acc) (if (%null? xs) acc (rev (%cdr xs) (%cons (%car xs) acc))))
(define (each-rule rules s ws acc) (if (%null? rules) acc (each-rule (%cdr rules) s ws (rev ((%car rules) s ws) acc))))
(define (slow-check forms)
  (let ((ss (map summary (fns-in forms (quote ())))))
    (let ((ws (walks ss)) (rules (RULES)))
      (let go ((ss ss) (acc (quote ())))
        (if (%null? ss) acc (go (%cdr ss) (each-rule rules (%car ss) ws acc)))))))
