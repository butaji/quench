; js-pattern.qc: destructuring patterns and tagged templates on js.qc's core (loaded after it, like every qc/kernel/js-*.qc).
;
; A pattern compiles to (fn (env v)). An element (one target with its default) compiles to
; (fn (env get)): the target's reference is evaluated first, then (get env) gives the value, the
; default applies when it is undefined, and the store follows. The iterator of an array pattern
; is closed when the pattern ends early or throws; object rest copies the keys not yet taken.

; ---- one target: its reference (evaluated before the value) and its store ----
(define (dst-plain-member? t)
  (if (%eq? (kid t 3) 2) #f (if (%eq? (tag (kid t 1)) (quote Super)) #f #t)))
; (fn (env) ref): an assignment member target's base and key; other targets have no reference
(define (dst-ref t sc mode)
  (if (%eq? mode (quote assign))
      (if (%eq? (tag t) (quote Member))
          (if (dst-plain-member? t)
              (let ((o (cx (kid t 1) sc)) (k (member-key t sc)))
                (fn (env) (let* ((ov (o env)) (kv (to-key (k env)))) (%cons ov kv))))
              (fn (env) (quote ())))
          (fn (env) (quote ())))
      (fn (env) (quote ()))))
; (fn (env ref v)): stores v into the target
(define (dst-put t sc mode)
  (cond ((str-node? t) (let ((s (cx-init (name-of t) sc))) (fn (env r v) (s env v))))
        ((%eq? (tag t) (quote Ident)) (let ((s (cx-set (name-of (kid t 1)) sc))) (fn (env r v) (s env v))))
        ((%eq? (tag t) (quote Member))
         (if (dst-plain-member? t)
             (let ((strict (strict? sc))) (fn (env r v) (js-put (%car r) (%cdr r) v strict)))
             (let ((s (cx-assign-target t sc))) (fn (env r v) (s env v)))))
        ((dst-walk-node? t) (let ((p (cx-pattern t sc mode))) (fn (env r v) (p env v))))
        (else (fn (env r v) (throw-syntax (quote unsupported-pattern-target))))))
(define (dst-walk-node? t)
  (if (pair? t) (if (str-node? t) #f (dst-walk-tag? (tag t))) #f))
(define (dst-walk-tag? g)
  (cond ((%eq? g (quote ObjPat)) #t) ((%eq? g (quote ObjTarget)) #t)
        ((%eq? g (quote ArrPat)) #t) ((%eq? g (quote ArrTarget)) #t) (else #f)))
(define (dst-default-node? p)
  (if (pair? p) (if (str-node? p) #f (if (%eq? (tag p) (quote DefaultPat)) #t (%eq? (tag p) (quote DefaultTarget)))) #f))
; a default for target t: an anonymous function takes the name of an identifier target
(define (dst-default-cx t dn sc)
  (cond ((str-node? t) (cx-named dn (name-of t) sc))
        ((if (pair? t) (%eq? (tag t) (quote Ident)) #f) (cx-named dn (name-of (kid t 1)) sc))
        (else (cx dn sc))))
; the element for target t with default dn (() for none)
(define (dst-elem t dn sc mode)
  (let ((rf (dst-ref t sc mode)) (pf (dst-put t sc mode)))
    (if (%null? dn)
        (fn (env get) (let ((r (rf env))) (pf env r (get env))))
        (let ((d (dst-default-cx t dn sc)))
          (fn (env get) (let* ((r (rf env)) (v (get env))) (pf env r (if (%null? v) (d env) v))))))))
; the element for a pattern node, which may be a default pattern or target
(define (dst-elem-node p sc mode)
  (if (dst-default-node? p) (dst-elem (kid p 1) (kid p 2) sc mode) (dst-elem p (quote ()) sc mode)))

; ---- array patterns: the iterator record is [iterator next done] ----
(define (dst-done? rec) (%eq? (%load rec 2) #t))
; the next value, or () once done (an iterator that throws counts as done)
(define (dst-step rec)
  (if (dst-done? rec) (quote ())
      (let ((out (try-run (fn (e) (iter-step rec #f)) (quote ()))))
        (if (%eq? (%car out) OK)
            (let ((x (%cdr out))) (if (%eq? x DONE) (quote ()) x))
            (begin (%store rec 2 #t) (js-throw (%cdr out)))))))
(define (dst-collect rec)
  (let ((x (dst-step rec))) (if (dst-done? rec) (quote ()) (%cons x (dst-collect rec)))))
; the rest element: its reference, then the remaining values as an array
(define (dst-rest-step rest sc mode)
  (if (%null? rest) #f
      (let ((rf (dst-ref rest sc mode)) (pf (dst-put rest sc mode)))
        (fn (env rec) (let* ((r (rf env)) (a (mkarray (dst-collect rec)))) (pf env r a))))))
(define (dst-arr-body els rs env rec)
  (if (%null? els)
      (if rs (rs env rec) (quote ()))
      (let ((e (%car els)))
        (begin (if e (e env (fn (x) (dst-step rec))) (dst-step rec))
               (dst-arr-body (%cdr els) rs env rec)))))
(define (dst-arr-walk els rs env v)
  (let* ((rec (get-iterator v)) (out (try-run (fn (e) (dst-arr-body els rs env rec)) env)))
    (if (%eq? (%car out) OK)
        (begin (if (dst-done? rec) 0 (iter-close rec #f)) (quote ()))
        (begin (if (dst-done? rec) 0 (dst-close-abrupt rec (%cdr out))) (js-throw (%cdr out))))))
; a generator's return closes the iterator with a return completion, so its errors propagate;
; a throw closes quietly
(define (dst-close-abrupt rec v) (if (gen-return-marker? v) (iter-close rec #f) (iter-close-quiet rec #f)))
(define (cx-arr-pat elems rest sc mode)
  (let ((els (map (fn (p) (if (%eq? p #f) #f (dst-elem-node p sc mode))) elems))
        (rs (dst-rest-step rest sc mode)))
    (fn (env v) (dst-arr-walk els rs env v))))

; ---- object patterns: each property's key is evaluated, then its element runs ----
(define (dst-prop-el p sc mode)
  (if (if (%eq? (tag p) (quote PropTarget)) (not (%null? (kid-or p 4))) #f)
      (dst-elem (kid p 2) (kid p 4) sc mode)
      (dst-elem-node (kid p 2) sc mode)))
; js.qc's copy-data-props tests an entry with pair?, which is never true of an entry block, so
; this copy tests it with %null? (the same copy, until js.qc is fixed)
(define (dst-copy-props o v skip)
  (if (nullish? v) 0
      (let ((s (to-object v)))
        (for-each-key (own-keys s)
          (fn (k) (if (mem? k skip) 0
                      (let ((d (gopd s k)))
                        (if (%null? d) 0 (if (has-flag? d 2) (def-data o k (js-get s k) 7) 0)))))))))
(define (dst-obj-rest rest sc mode)
  (if (%null? rest) #f
      (let ((rf (dst-ref rest sc mode)) (pf (dst-put rest sc mode)))
        (fn (env v skip) (let* ((r (rf env)) (o (plain-object))) (begin (dst-copy-props o v skip) (pf env r o)))))))
(define (dst-obj-props ps rs env v skip)
  (if (%null? ps)
      (if rs (rs env v skip) (quote ()))
      (let* ((p (%car ps)) (k ((%car p) env)))
        (begin ((%cdr p) env (fn (e) (js-get v k)))
               (dst-obj-props (%cdr ps) rs env v (if rs (%cons k skip) skip))))))
(define (cx-obj-pat props rest sc mode)
  (let ((ps (map (fn (p) (%cons (prop-key-cx (kid p 1) (kid p 3) sc) (dst-prop-el p sc mode))) props))
        (rs (dst-obj-rest rest sc mode)))
    (fn (env v) (if (nullish? v) (throw-type (quote cannot-destructure-nullish)) (dst-obj-props ps rs env v (quote ()))))))

; ---- entry points ----
(define (cx-pattern p sc mode)
  (cond ((dst-walk-node? p)
         (cond ((if (%eq? (tag p) (quote ObjPat)) #t (%eq? (tag p) (quote ObjTarget))) (cx-obj-pat (kid p 1) (kid-or p 2) sc mode))
               (else (cx-arr-pat (kid p 1) (kid-or p 2) sc mode))))
        (else (let ((el (dst-elem-node p sc mode))) (fn (env v) (el env (fn (e) v)))))))

; ---- tagged templates: the template object is made once per site, on its first run ----
; (tpl-freeze o): the object is not extensible and its own properties are read-only and non-configurable
(define (tpl-freeze o) (begin (prevent-extensions o) (for-each-key (own-keys o) (fn (k) (tpl-freeze-key o k)))))
(define (tpl-freeze-key o k)
  (let ((e (gopd o k)))
    (if (%null? e) 0 (js-define o k (mkdesc (quote ()) (quote ()) (quote ()) (%or 512 128))))))
(define (tpl-make cooked raw)
  (let ((c (mkarray cooked)) (r (mkarray raw)))
    (begin (tpl-freeze r) (def-data c (quote raw) r 0) (tpl-freeze c) c)))
(define (cx-tagged e sc)
  (let* ((cooked (map (fn (c) (if (%eq? (tag c) (quote Ident)) (quote ()) (name-of (kid c 1)))) (kid (kid e 1) 1)))
         (raw (map (fn (c) (name-of (kid c 1))) (kid (kid e 2) 1)))
         (cache (box (quote ()))))
    (fn (env) (let ((o (%load cache 0)))
                (if (obj? o) o (let ((n (tpl-make cooked raw))) (begin (%store cache 0 n) n)))))))
