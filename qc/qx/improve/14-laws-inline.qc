; ---- laws derived from the program: inline a small helper ----
; A helper is a (define (F P...) BODY) whose one body is small and reads only its parameters, kernel ops
; (%...), the surface op aliases and if/quote: it calls nothing of the program, so its meaning is the same
; at every call. F must be defined once and never be a parameter or a let name anywhere (no call site can
; mean another F). Each helper gives two rows: its body with each parameter replaced by its argument
; (guarded: every argument is simple, so dropping, repeating or reordering it changes nothing), and its
; body under a let of fresh names (any argument, each evaluated once, in order). The loop measures which
; pays; see renames-op? for which are written. A helper that calls helpers becomes one once they are inlined into it (the next round).
(define (INLINE-MAX-NODES) 16)
(define (INLINE-WORDS) (tbl-set-of (quote (if quote = < <= > >= + - * / #t #f))))
(define (PURE-OPS) (tbl-set-of (quote (%car %cdr %add %sub %mul %eq %eq? %null? %kind %lt %le %load %len %symbyte %hash %and %or
                                        %shl %shr %byte-len = < <= > >= + - *))))
(define (inline-laws forms)
  (let ((bound (binder-counts forms)) (words (INLINE-WORDS)))
    (append-all (map (fn (f) (helper-rows f)) (keep (fn (f) (helper? f bound words)) forms)))))
(define (helper? f bound words)
  (if (fn-define? f)
      (let ((name (%car (nth f 1))) (ps (%cdr (nth f 1))))
        (if (= (tbl-get bound name 0) 1)
            (if (%null? (drop-n f 3))
                (if (< (nodes (nth f 2)) (+ (INLINE-MAX-NODES) 1)) (local-only? (nth f 2) (tbl-set-of ps) words) #f)
                #f)
            #f))
      #f))
(define (fn-define? f) (if (pair? f) (if (%eq? (%car f) (quote define)) (if (pair? (%cdr f)) (pair? (nth f 1)) #f) #f) #f))
(define (nodes t) (if (pair? t) (+ 1 (sum (map nodes t))) 1))
(define (local-only? t ps words)
  (cond ((pair? t) (if (%eq? (%car t) (quote quote)) (not-pair? (nth t 1)) (all? (fn (x) (local-only? x ps words)) t)))
        ((sym? t) (if (tbl-has? ps t) #t (if (= (%symbyte t 0) 37) #t (tbl-has? words t))))
        (else #t)))
(define (all? f xs) (if (%null? xs) #t (if (f (%car xs)) (all? f (%cdr xs)) #f)))
; every name a binder of forms binds, with how often: define heads, parameters and let names (a name
; bound twice cannot be inlined by name). Form tags as in FORM-TAGS (20-sites.qc).
(define (binder-counts forms)
  (let ((t (tbl-new 0)) (tags (FORM-TAGS)))
    (begin (each (fn (f) (binders f t tags)) forms) t)))
(define (bind! t x) (if (sym? x) (tbl-put! t x (+ 1 (tbl-get t x 0))) t))
(define (bind-head! t h) (if (pair? h) (each (fn (x) (bind! t x)) h) (bind! t h)))
(define (binders-from e i t tags) (each (fn (x) (binders x t tags)) (drop-n e i)))
(define (binders e t tags)
  (cond ((not-pair? e) t)
        ((fn-term? e) (begin (bind-head! t (nth e 1)) (binders-from e 2 t tags) t))
        (else (case (if (sym? (%car e)) (tbl-get tags (%car e) 0) 0)
                ((1) t)
                ((2) (begin (bind-head! t (nth e 1)) (binders-from e 2 t tags) t))
                ((3) (let ((named (sym? (nth e 1))))
                       (begin (if named (bind! t (nth e 1)) t)
                              (each (fn (b) (if (pair? b) (begin (bind! t (%car b)) (binders-from b 1 t tags)) t)) (nth e (if named 2 1)))
                              (binders-from e (if named 3 2) t tags) t)))
                (else (begin (binders-from e 0 t tags) t))))))
; the two rows of helper f
(define (helper-rows f)
  (let ((name (%car (nth f 1))) (ps (%cdr (nth f 1))) (body (nth f 2)))
    (let ((vs (map (fn (p) (%symcat (quote ?) p)) ps)) (fresh (map (fn (i) (%symcat (quote x%) (itos i))) (range 0 (len ps)))))
      (if (renames-op? body ps)
          (list (list (%symcat (quote inline-) name) (%cons name vs) (%cons (%car body) vs) (quote any)))
          (list (list (%symcat (quote inline-) name) (%cons name vs) (subst-names body (pairs-table ps vs))
                      (if (in-order? body ps) (quote any) (%cons (quote simple) vs)) (quote rule))
                (list (%symcat (quote inline-let-) name) (%cons name vs)
                      (list (quote let) (map (fn (i) (list (nth fresh i) (nth vs i))) (range 0 (len ps))) (subst-names body (pairs-table ps fresh)))
                      (quote any) (quote rule)))))))
; a wrapper that only renames a kernel op, (define (F P...) (%op P...)): its calls become the op in the
; source (a rename names no domain concept). Any other helper names one, so its inlining is a rule of the
; build, measured here and never written into the source.
(define (renames-op? body ps) (if (pair? body) (if (sym? (%car body)) (if (= (%symbyte (%car body) 0) 37) (tbl-equal? (%cdr body) ps) #f) #f) #f))
; a body with no if that reads each parameter once, in order: substituting the arguments evaluates each
; once, in the call's order, so any argument may be substituted
(define (in-order? body ps) (if (has-if? body) #f (tbl-equal? (uses body (tbl-set-of ps) (quote ())) (rev ps (quote ())))))
(define (has-if? t) (if (pair? t) (if (%eq? (%car t) (quote if)) #t (if (%eq? (%car t) (quote quote)) #f (has? has-if? t))) #f))
(define (uses t ps acc)
  (cond ((pair? t) (if (%eq? (%car t) (quote quote)) acc (let go ((ts t) (acc acc)) (if (pair? ts) (go (%cdr ts) (uses (%car ts) ps acc)) acc))))
        ((sym? t) (if (tbl-has? ps t) (%cons t acc) acc))
        (else acc)))
(define (pairs-table xs ys) (let ((t (tbl-new 0))) (begin (each (fn (i) (tbl-put! t (nth xs i) (nth ys i))) (range 0 (len xs))) t)))
(define (subst-names t m)
  (cond ((pair? t) (if (%eq? (%car t) (quote quote)) t (map (fn (x) (subst-names x m)) t)))
        ((sym? t) (tbl-get m t t))
        (else t)))
; a simple term: evaluating it has no effect and can be repeated, dropped or moved
(define (simple-term? t ops)
  (cond ((pair? t) (if (%eq? (%car t) (quote quote)) #t (if (tbl-has? ops (%car t)) (all? (fn (x) (simple-term? x ops)) (%cdr t)) #f)))
        (else #t)))
