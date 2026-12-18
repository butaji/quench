; The metacircular interpreter: a CPS evaluator, written in the DSL, for the forms eval.rs runs.
;
; Values are the terms eval.rs produces, with two deliberate differences:
;   (iclosure params body env)  an interpreted closure (eval.rs builds (closure ...))
;   (icont k)                   a captured continuation; k is an object continuation
; Primitives are (prim name), as in eval.rs. Environments are alists ((name value) ...),
; newest first. Symbols with no local binding resolve through the interpreted globals, then
; through the host (`(eval name)`): the same order as eval.rs, so the values coincide.
;
; Control (Danvy and Filinski 1990, one meta-continuation):
;   (ev e env k mk)   evaluates e. k is an object continuation (fn (v mk) ...), mk is the
;                     meta-continuation (fn (v) ...) of the innermost enclosing reset.
;   reset body        runs body with object continuation (fn (v m) (m v)), which hands the
;                     value to whatever meta-continuation is current, and meta-continuation
;                     (fn (v) (k v mk)), which continues the reset's own continuation.
;   shift k body      binds k to (icont k-site), where k-site is the shift's object
;                     continuation. body runs with object continuation (fn (v m) (mk v)):
;                     the shift aborts to the reset's meta-continuation.
;   (icont c) applied to v, at a call site with object continuation k and meta mk, runs
;                     (c v (fn (w) (k w mk))): the captured frames return their value to
;                     the call site, so calling k is an ordinary call, not an abort.
; Every call of a continuation is a tail call, so the machine's stack does not grow.
;
; Kernel primitives are applied by building the call term with quoted arguments and
; evaluating it: (eval (cons name (quote arg) ...)). The arguments are values, so quoting
; keeps them intact. Host closures (prelude functions, closure values from eval.rs) are
; applied by evaluating (let ((param (quote arg)) ...) body) in their captured environment.
; Interpreted closures cannot be passed to host closures: host code calls them with the
; host evaluator, which has no rule for (iclosure ...).

; ---- Globals: one kernel cell holds an alist, newest first --------------------------------

(define interp-cell (alloc 1))

; Defines `name` as `v` in the interpreted globals.
(define global-set! (fn (name v)
  (store! interp-cell 0 (cons (list name v) (load interp-cell 0)))))

; The value of a global name: interpreted globals, then the host (prelude globals, true,
; false, eval and kernel primitives), which yields (prim name) for a kernel primitive.
(define lookup-global (fn (name)
  (let ((g (assoc name (load interp-cell 0))))
    (if (nil? g) (eval name) (item g 1)))))

; The value of a symbol: its local binding in env, else its global value.
(define lookup-var (fn (name env)
  (let ((local (assoc name env)))
    (if (nil? local) (lookup-global name) (item local 1)))))

; ---- Small helpers on values and environments ---------------------------------------------

; Whether v is a non-empty list headed by the symbol tag.
(define tagged? (fn (v tag)
  (if (or (list? v) (fn? v)) (if (nil? v) false (eq (item v 0) tag)) false)))

; Only nil and false are false, as in eval.rs.
(define truthy? (fn (v) (and (not (nil? v)) (not (eq v false)))))

; A body of several forms is one (do ...), as in eval.rs.
(define body-of (fn (forms)
  (if (eq (len forms) 1) (first forms) (cons 'do forms))))

; Extends env with each parameter bound to its argument (the caller checks the lengths).
; A variadic `(fn args body)` binds its symbol to the list of all the arguments.
(define bind-params (fn (params args env)
  (if (sym? params) (cons (list params args) env)
  (if (nil? params) env
    (bind-params (rest params) (rest args) (cons (list (first params) (first args)) env))))))
(define arity-ok? (fn (params args) (or (sym? params) (eq (len params) (len args)))))

(define quote-value (fn (v) (list 'quote v)))

; Wraps body in one (let ((name (quote value))) ...) per binding of env. env is newest
; first; wrapping the oldest first makes the newest binding the innermost, so it wins.
(define env-wrap (fn (env body)
  (if (nil? env) body
    (env-wrap (rest env)
      (list 'let (list (list (item (first env) 0) (quote-value (item (first env) 1)))) body)))))

; ---- Applying values ----------------------------------------------------------------------

; A kernel primitive: evaluate the call with quoted arguments in the kernel.
(define apply-prim (fn (f args)
  (eval (cons (item f 1) (map quote-value args)))))

; A closure from eval.rs (host code): evaluate its body with the arguments bound.
(define apply-rust (fn (f args)
  (if (arity-ok? (item f 1) args)
    (eval (env-wrap (bind-params (item f 1) args (env-pairs (item f 3))) (item f 2)))
    (fail! (list 'arity f)))))

; An interpreted closure: evaluate its body in its environment extended by the arguments.
(define apply-iclosure (fn (f args k mk)
  (if (arity-ok? (item f 1) args)
    (ev (item f 2) (bind-params (item f 1) args (item f 3)) k mk)
    (fail! (list 'arity f)))))

; Applies f to args; k and mk are the call site's continuations.
(define apply-fn (fn (f args k mk)
  (if (tagged? f 'iclosure) (apply-iclosure f args k mk)
  (if (tagged? f 'icont) ((item f 1) (first args) (fn (w) (k w mk)))
  (if (tagged? f 'closure) (k (apply-rust f args) mk)
  (if (tagged? f 'prim) (k (apply-prim f args) mk)
    (fail! (list 'not-callable f))))))))

; ---- Evaluation ---------------------------------------------------------------------------

; Evaluates e in env and passes the value to k.
(define ev (fn (e env k mk)
  (if (sym? e) (k (lookup-var e env) mk)
  (if (list? e) (if (nil? e) (k e mk) (ev-form e env k mk))
    (k e mk)))))

; A list is a special form when its head is one of the specials, else an application.
(define ev-form (fn (e env k mk)
  (let ((special (assoc (first e) specials)))
    (if (nil? special) (ev-app e env k mk) ((item special 1) e env k mk)))))

; Application: the head, then the arguments left to right, then the call.
(define ev-app (fn (e env k mk)
  (ev (first e) env
    (fn (f m) (ev-args (rest e) env () (fn (vals m2) (apply-fn f vals k m2)) m))
    mk)))

; Evaluates the expressions es in order, appending their values to acc.
(define ev-args (fn (es env acc k mk)
  (if (nil? es) (k acc mk)
    (ev (first es) env (fn (v m) (ev-args (rest es) env (append1 acc v) k m)) mk))))

; ---- Special forms ------------------------------------------------------------------------

(define ev-quote (fn (e env k mk) (k (item e 1) mk)))

; The else branch is nil when the form has none, as in eval.rs.
(define else-branch (fn (e) (if (eq (len e) 4) (item e 3) ())))

(define ev-if (fn (e env k mk)
  (ev (item e 1) env
    (fn (c m) (ev (if (truthy? c) (item e 2) (else-branch e)) env k m))
    mk)))

; A closure over the current environment; its body is the form's body.
(define ev-fn (fn (e env k mk)
  (k (list 'iclosure (item e 1) (body-of (rest (rest e))) env) mk)))

; Forms in order; the value is the last one's (nil for no forms).
(define ev-seq (fn (forms env k mk)
  (if (nil? forms) (k () mk)
  (if (nil? (rest forms)) (ev (first forms) env k mk)
    (ev (first forms) env (fn (v m) (ev-seq (rest forms) env k m)) mk)))))

(define ev-do (fn (e env k mk) (ev-seq (rest e) env k mk)))

; Bindings in order, each seeing the ones before it, then the body.
(define bind-seq (fn (bs body env k mk)
  (if (nil? bs) (ev body env k mk)
    (let ((name (item (first bs) 0)))
      (ev (item (first bs) 1) env
        (fn (v m) (bind-seq (rest bs) body (cons (list name v) env) k m))
        mk)))))

(define ev-let (fn (e env k mk)
  (bind-seq (item e 1) (body-of (rest (rest e))) env k mk)))

; Defines a global; the value is the defined value.
(define ev-define (fn (e env k mk)
  (let ((name (item e 1)))
    (ev (item e 2) env (fn (v m) (do (global-set! name v) (k v m))) mk))))

; The body's value, or a value passed out by a shift in it, is the value of the reset.
(define ev-reset (fn (e env k mk)
  (ev-seq (rest e) env (fn (v m) (m v)) (fn (v) (k v mk)))))

; Binds k to the continuation of this shift, then runs the body; the body's value aborts to
; the enclosing reset's meta-continuation.
(define ev-shift (fn (e env k mk)
  (ev-seq (rest (rest e))
    (cons (list (item e 1) (list 'icont k)) env)
    (fn (v m) (mk v))
    mk)))

; The special forms by head symbol; any other head is an application.
(define specials (list (list 'quote ev-quote) (list 'if ev-if) (list 'fn ev-fn)
  (list 'let ev-let) (list 'do ev-do) (list 'define ev-define)
  (list 'reset ev-reset) (list 'shift ev-shift)))

; ---- Entry point --------------------------------------------------------------------------

; Runs expr in env with an empty interpreted global store. A shift with no enclosing reset
; reaches the top-level meta-continuation, which faults as eval.rs does (NoReset).
(define interp (fn (expr env)
  (do (store! interp-cell 0 ())
      (ev expr env (fn (v m) v) (fn (v) (fail! (list 'no-reset v)))))))
