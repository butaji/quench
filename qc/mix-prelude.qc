;; legacy: mutates
; mix-prelude.qc: cells for subject programs running unspecialized. Specialized, mix makes each
; cell a residual variable (see mix-resolve.qc); here it is a one-slot table.

(define (cell v) (list v))
(define (cell-get c) (get c 1))
(define (cell-set! c v) (put! c 1 v))

; ---- residual code builders ----
; The one place residual code is made. mix's residual forms (let, if, do, set!, copies of nodes,
; tuples of values) are built only through these, so the representation can change here alone.
; A residual form is a Block node the primitive `code` makes of its items (residual.rs). A residual
; list grown by code-add! (a list's `put!` past its end) is a Block node (code-table), or a table
; converted when it becomes an item (code-open's head, a tuple). Fixed arity (not varargs), so mix
; can specialize them; each body is one application, so mix unfolds them away.
(define (code0 head) (code head))
(define (code1 head a) (code head a))
(define (code2 head a b) (code head a b))
(define (code3 head a b c) (code head a b c))
(define (code-open head) (list head))
(define (code-add! node x) (put! node (+ (len node) 1) x))
(define (tuple0) (list))
(define (tuple1 a) (list a))
(define (tuple2 a b) (list a b))
(define (tuple3 a b c) (list a b c))
(define (tuple4 a b c d) (list a b c d))
(define (code-table) (code))

; Stable facts (mix-fold.qc): read as any global or field; written through stable-set! and
; stable-put!, which revert each residual function folded under the fact to its generic version.
(define (stable name) (global-get name))
(define (stable-field name k) (get (global-get name) k))

; The residual functions folded under each fact's key: (name generic) pairs.
(define DEPENDENTS (table))

(define (depend! key name generic)
  (let ((l (get DEPENDENTS key)))
    (if (not l) (do (set! l (table)) (put! DEPENDENTS key l)))
    (put! l (+ (len l) 1) (list name generic))))

(define (invalidate! key)
  (let ((l (get DEPENDENTS key)) (i 1))
    (put! DEPENDENTS key nil)
    (while (and l (<= i (len l)))
      (global-set! (get (get l i) 1) (get (get l i) 2))
      (set! i (+ i 1)))))

(define (stable-set! name v) (global-set! name v) (invalidate! name))
(define (stable-put! name k v) (put! (global-get name) k v) (invalidate! (.. name "." k)))

; A method call o:name(args): residual, the VM's self call (send).
(define (method o name ...) (call* (get o name) o (...)))

; A function's varargs as one value, and all of them again (Lua's table.pack and table.unpack).
(define (va-pack ...) (call* (get table "pack") (...)))
(define (va-all va) (va-rest va 0))
; Their count, value i (0-based, nil past the end) and the values from i on.
(define (va-count va) (get va "n"))
(define (va-get va i) (get va (+ i 1)))
(define (va-rest va i) (call* (get table "unpack") va (+ i 1) (get va "n")))

; (at line e): e, whose code carries its source line once specialized.
(define (at line e) e)

; A call's arguments as a chain of values, one each: (call* f a (call* vals%cons b
; (vals%none))) is (f a b), as mix folds it (mix-fold.qc); a list's builder and a method call
; as functions. Their names hold a "%", so no subject program defines them.
(define (vals%cons x ...) (return* x (...)))
(define (vals%none ...) (return* (...)))
(define (list%of ...) (list* (...)))
(define (send%of o name ...) (call* (get o name) o (...)))
(define (concat%of ...)
  (let ((xs (list* (...))) (s "") (i 1))
    (while (<= i (len xs))
      (set! s (.. s (get xs i)))
      (set! i (+ i 1)))
    s))

; (fn-cells params va f): a function of the parameters the list (name mut rest) names, which calls
; f with the list of their cells, and its varargs when va (mix-resolve.qc).
(define (fn-cells params va f)
  (let ((n (params-count params)))
    (fn (...)
      (let ((xs (call* va-pack (...))))
        (call* f (cells-of xs n) (call* (get table "unpack") xs (+ n 1) (get xs "n")))))))

(define (params-count params) (if params (+ 1 (params-count (get params 3))) 0))

; (values-cells params (fn () e) f): f called with the cells of e's values, one per parameter.
(define (values-cells params e f)
  (f (cells-of (call* va-pack (e)) (params-count params))))

; (forin-cells params f s ctl body): the generic for, body called with its variables' cells.
(define (forin-cells params f s ctl body)
  (let ((n (params-count params)) (c ctl) (go #t))
    (while go
      (let ((xs (call* va-pack (f s c))))
        (if (= (get xs 1) nil)
            (set! go #f)
            (do (set! c (get xs 1))
                (body (cells-of xs n))))))))

(define (cells-of xs n)
  (let ((cs (list)) (i 1))
    (while (<= i n)
      (put! cs i (cell (get xs i)))
      (set! i (+ i 1)))
    cs))
