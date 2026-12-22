; unfold.qc: the one shared unfold rule of QC (qc/kernel/LAWS.md: one-line helper calls). (unfold TERM) takes a
; KQ term (data: the 7 forms of src/kernel/mod.rs node) and returns an equivalent KQ term in which calls of small
; non-recursive functions are replaced by their bodies. Needs lib/table.qc.
;
; A let binding (F (fn (P...) BODY)) is a candidate when BODY has at most UNFOLD-MAX-NODES nodes and holds no fn,
; let, reset, shift or quote of a list. The candidates of one let group are unfoldable when every call in their
; bodies to a group member is to an unfoldable member (a fixpoint, so recursion never unfolds).
;
; A call (F A...) of an unfoldable F, in scope, with as many arguments as parameters becomes
;   (let ((P' A') ...) BODY')
; where a symbol, number or (quote ATOM) argument is substituted for its parameter instead of bound, and P' is the
; parameter with a suffix: at the k-th nesting of unfolding the suffix is k "%" after a base, "%u" unless some symbol
; of the term contains it (then more u's). The arguments are walked
; at the call site's suffix, and BODY' at the next one, so an argument can never see a binder of its own depth.
;
; Scope: each binding gets a serial number (env: name -> serial, restored when the binder ends). A candidate records
; the serial of each free name of its body; a call unfolds only when every such name still has the same serial here,
; so a body never sees a name that a binder between its definition and the call has rebound.
;
; Tables: env (name -> serial), unf (serial -> (PARAMS BODY SNAPSHOT)), and the group tables of table.qc. A state is
; a 4-word block: env, unf, the next serial, and ft, the forms table (u-forms: head symbol -> tag). Note that 0 is false
; in QC, so sizes are tested with (u-no? n).
(define (UNFOLD-MAX-NODES) 16)

; ---- term shape
(define (u-pair? x) (if (%null? x) #f (%eq? (%kind x) (quote list))))
(define (u-sym? x) (%eq? (%kind x) (quote sym)))
(define (u-no? x) (%eq? x #f))
(define (u-nth xs i) (if (%eq? i 0) (%car xs) (u-nth (%cdr xs) (%sub i 1))))
(define (u-head? e name) (if (u-pair? e) (if (u-sym? (%car e)) (%eq? (%car e) name) #f) #f))
(define (u-atom? a) (if (u-pair? a) #f (if (%null? a) #f #t)))
(define (u-list-datum? x) (if (u-pair? x) #t (%null? x)))
; an argument that substitutes for its parameter: a symbol, a number, or (quote ATOM)
(define (u-simple? a) (if (u-atom? a) #t (if (u-head? a (quote quote)) (u-atom? (u-nth a 1)) #f)))

; ---- the forms table: head symbol -> tag (1 fn, 2 let, 3 shift, 4 reset, 5 if); a head that is not a form has tag 0
(define (u-forms)
  (let ((t (tbl-new 0)))
    (begin (tbl-put! t (quote fn) 1) (tbl-put! t (quote let) 2) (tbl-put! t (quote shift) 3)
           (tbl-put! t (quote reset) 4) (tbl-put! t (quote if) 5) t)))
(define (u-tag ft e) (if (u-sym? (%car e)) (tbl-get ft (%car e) 0) 0))

; ---- sizes: the nodes of a body (every list and atom), or #f when it holds a fn, let, reset, shift, or a quote
; of a list
(define (u-sum es ft)
  (if (%null? es) 0
      (let ((a (u-size (%car es) ft)) (b (u-sum (%cdr es) ft)))
        (if (u-no? a) #f (if (u-no? b) #f (%add a b))))))
(define (u-size-list e ft) (let ((s (u-sum e ft))) (if (u-no? s) #f (%add 1 s))))
(define (u-size e ft)
  (if (u-pair? e)
      (if (u-head? e (quote quote))
          (if (u-list-datum? (u-nth e 1)) #f 3)
          (case (u-tag ft e)
            ((1 2 3 4) #f)
            (else (u-size-list e ft))))
      1))
(define (u-small? body ft) (let ((n (u-size body ft))) (if (u-no? n) #f (%le n (UNFOLD-MAX-NODES)))))

; ---- the symbols of a term not under quote (the free names of a body, with its parameters removed later), and
; the symbols in call position (the heads of applications)
(define (u-syms e acc)
  (cond ((u-pair? e) (if (u-head? e (quote quote)) acc (u-syms-all e acc)))
        ((u-sym? e) (%cons e acc))
        (else acc)))
(define (u-syms-all es acc) (if (%null? es) acc (u-syms-all (%cdr es) (u-syms (%car es) acc))))
(define (u-heads e acc)
  (if (u-pair? e)
      (if (u-head? e (quote quote)) acc
          (u-heads-all e (if (u-sym? (%car e)) (%cons (%car e) acc) acc)))
      acc))
(define (u-heads-all es acc) (if (%null? es) acc (u-heads-all (%cdr es) (u-heads (%car es) acc))))

; ---- the state: env (name -> serial, #f when unbound), unf (serial -> info), and the next serial
(define (u-state)
  (let ((s (%alloc 4)))
    (begin (%store s 0 (tbl-new 0)) (%store s 1 (tbl-new 0)) (%store s 2 1) (%store s 3 (u-forms)) s)))
(define (u-ft st) (%load st 3))
(define (u-serial! st)
  (let ((n (%load st 2))) (begin (%store st 2 (%add n 1)) n)))
(define (u-env-get st x) (tbl-get (%load st 0) x #f))
; binds each name of xs to a new serial; returns saved (name . old) pairs, consed onto saved
(define (u-bind st xs saved)
  (if (%null? xs) saved
      (let ((old (u-env-get st (%car xs))))
        (begin (tbl-put! (%load st 0) (%car xs) (u-serial! st))
               (u-bind st (%cdr xs) (%cons (%cons (%car xs) old) saved))))))
(define (u-restore! st saved)
  (if (%null? saved) 0
      (begin (tbl-put! (%load st 0) (%car (%car saved)) (%cdr (%car saved)))
             (u-restore! st (%cdr saved)))))

; ---- the walk: every term of the program, with the calls of unfoldable functions replaced
(define (u-map es st sfx)
  (if (%null? es) (quote ())
      (%cons (u-walk (%car es) st sfx) (u-map (%cdr es) st sfx))))
(define (u-walk e st sfx)
  (if (u-pair? e)
      (if (u-sym? (%car e))
          (if (u-head? e (quote quote)) e
              (case (u-tag (u-ft st) e)
                ((1) (u-fn e st sfx))
                ((2) (u-let e st sfx))
                ((3) (u-shift e st sfx))
                ((4 5) (u-map e st sfx))
                (else (u-call e st sfx))))
          (u-map e st sfx))
      e))
(define (u-fn e st sfx)
  (let* ((ps (u-nth e 1))
         (saved (u-bind st ps (quote ())))
         (body (u-walk (u-nth e 2) st sfx)))
    (begin (u-restore! st saved) (list (quote fn) ps body))))
(define (u-shift e st sfx)
  (let* ((k (u-nth e 1))
         (saved (u-bind st (%cons k (quote ())) (quote ())))
         (body (u-walk (u-nth e 2) st sfx)))
    (begin (u-restore! st saved) (list (quote shift) k body))))
(define (u-names bs) (if (%null? bs) (quote ()) (%cons (u-nth (%car bs) 0) (u-names (%cdr bs)))))
(define (u-walk-binds bs st sfx)
  (if (%null? bs) (quote ())
      (%cons (list (u-nth (%car bs) 0) (u-walk (u-nth (%car bs) 1) st sfx)) (u-walk-binds (%cdr bs) st sfx))))

; ---- a let: its group's candidates, their unfoldable fixpoint, the registration of those, then the walk
(define (u-let e st sfx)
  (let* ((bs (u-nth e 1))
         (saved (u-bind st (u-names bs) (quote ())))
         (cands (u-cands bs (tbl-set-of (u-names bs)) (u-ft st)))
         (ok (u-fix cands (tbl-new 0)))
         (new-bs (begin (u-register! st cands ok) (u-walk-binds bs st sfx)))
         (new-body (u-walk (u-nth e 2) st sfx)))
    (begin (u-restore! st saved) (list (quote let) new-bs new-body))))
(define (u-fn-binding? b)
  (if (u-pair? b) (if (u-sym? (u-nth b 0)) (u-head? (u-nth b 1) (quote fn)) #f) #f))
; the candidate record (NAME PARAMS BODY CALLS) of binding b, or #f; CALLS are the group members it calls
(define (u-cand b grp ft)
  (if (u-fn-binding? b)
      (let* ((f (u-nth b 1)) (ps (u-nth f 1)) (body (u-nth f 2)))
        (if (u-small? body ft) (list (u-nth b 0) ps body (u-calls body ps grp)) #f))
      #f))
(define (u-cands bs grp ft)
  (if (%null? bs) (quote ())
      (let ((c (u-cand (%car bs) grp ft)))
        (if c (%cons c (u-cands (%cdr bs) grp ft)) (u-cands (%cdr bs) grp ft)))))
(define (u-calls body ps grp) (u-group-calls (u-heads body (quote ())) grp (tbl-set-of ps)))
(define (u-group-calls hs grp pt)
  (cond ((%null? hs) (quote ()))
        ((if (tbl-has? pt (%car hs)) #f (tbl-has? grp (%car hs)))
         (%cons (%car hs) (u-group-calls (%cdr hs) grp pt)))
        (else (u-group-calls (%cdr hs) grp pt))))
(define (u-all-in? xs ok)
  (cond ((%null? xs) #t)
        ((tbl-has? ok (%car xs)) (u-all-in? (%cdr xs) ok))
        (else #f)))
; the unfoldable candidates: each pass adds those whose group calls are all unfoldable, until a pass adds none
(define (u-fix cands ok)
  (let loop ((ps cands) (keep (quote ())) (changed #f))
    (cond ((%null? ps) (if changed (u-fix keep ok) ok))
          ((u-all-in? (u-nth (%car ps) 3) ok)
           (begin (tbl-put! ok (u-nth (%car ps) 0) #t) (loop (%cdr ps) keep #t)))
          (else (loop (%cdr ps) (%cons (%car ps) keep) changed)))))
; the snapshot of an unfoldable candidate: each free name of its body with its serial at the definition
(define (u-snap vs pt st acc)
  (cond ((%null? vs) acc)
        ((tbl-has? pt (%car vs)) (u-snap (%cdr vs) pt st acc))
        (else (u-snap (%cdr vs) pt st (%cons (%cons (%car vs) (u-env-get st (%car vs))) acc)))))
(define (u-info st c)
  (let ((ps (u-nth c 1)) (body (u-nth c 2)))
    (list ps body (u-snap (u-syms body (quote ())) (tbl-set-of ps) st (quote ())))))
(define (u-register! st cands ok)
  (if (%null? cands) 0
      (let ((c (%car cands)))
        (begin (if (tbl-has? ok (u-nth c 0))
                   (tbl-put! (%load st 1) (u-env-get st (u-nth c 0)) (u-info st c))
                   0)
               (u-register! st (%cdr cands) ok)))))

; ---- a call: unfolded when its head is unfoldable here, with as many arguments as parameters, and its snapshot holds
(define (u-same-len? ps as)
  (cond ((%null? ps) (%null? as))
        ((%null? as) #f)
        (else (u-same-len? (%cdr ps) (%cdr as)))))
(define (u-snap-ok? snap st)
  (cond ((%null? snap) #t)
        ((%eq? (u-env-get st (%car (%car snap))) (%cdr (%car snap))) (u-snap-ok? (%cdr snap) st))
        (else #f)))
(define (u-fits? info e st)
  (if (u-same-len? (u-nth info 0) (%cdr e)) (u-snap-ok? (u-nth info 2) st) #f))
(define (u-call e st sfx)
  (let* ((s (u-env-get st (%car e)))
         (info (if s (tbl-get (%load st 1) s #f) #f)))
    (if (if info (u-fits? info e st) #f)
        (u-inline info e st sfx)
        (u-map e st sfx))))
; the parameters' bindings (in order) for the arguments; simple ones go into sub, the others get fresh names
(define (u-prep ps args sfx sub)
  (if (%null? ps) (quote ())
      (let ((p (%car ps)) (a (%car args)))
        (if (u-simple? a)
            (begin (tbl-put! sub p a) (u-prep (%cdr ps) (%cdr args) sfx sub))
            (let ((f (%symcat p sfx)))
              (begin (tbl-put! sub p f)
                     (%cons (list f a) (u-prep (%cdr ps) (%cdr args) sfx sub))))))))
(define (u-subst e sub)
  (cond ((u-sym? e) (tbl-get sub e e))
        ((u-pair? e) (if (u-head? e (quote quote)) e (u-subst-all e sub)))
        (else e)))
(define (u-subst-all es sub)
  (if (%null? es) (quote ()) (%cons (u-subst (%car es) sub) (u-subst-all (%cdr es) sub))))
(define (u-inline info e st sfx)
  (let* ((args (u-map (%cdr e) st sfx))
         (sub (tbl-new 0))
         (binds (u-prep (u-nth info 0) args sfx sub))
         (walked (u-walk (u-subst (u-nth info 1) sub) st (%symcat sfx (quote %)))))
    (if (%null? binds) walked (list (quote let) binds walked))))

; the suffix base: %u, with more u's while some symbol of the term (outside quote) contains it, so that a fresh name
; can never equal a name of the program
(define (u-at? s b i j n)
  (cond ((%le n j) #t)
        ((%eq? (%symbyte s (%add i j)) (%symbyte b j)) (u-at? s b i (%add j 1) n))
        (else #f)))
(define (u-in? s b i n m)
  (cond ((%lt (%sub m n) i) #f)
        ((u-at? s b i 0 n) #t)
        (else (u-in? s b (%add i 1) n m))))
; the first base no symbol contains: a symbol that contains b is checked again with b longer, so each
; symbol is passed once (one that didn't contain b can't contain a longer one)
(define (u-base-for syms b)
  (cond ((%null? syms) b)
        ((u-in? (%car syms) b 0 (%byte-len b) (%byte-len (%car syms))) (u-base-for syms (%symcat b (quote u))))
        (else (u-base-for (%cdr syms) b))))
(define (unfold term)
  (u-walk term (u-state) (u-base-for (u-syms term (quote ())) (quote %u))))
