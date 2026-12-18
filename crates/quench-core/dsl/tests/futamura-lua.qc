; The Futamura projections for Lua: lua-interp-prog (dsl/lua-interp.qc) specialized by mix. The
; subjects are Lua ASTs in qc_ast's layout, and each law runs the chunk's return value.
;   P1: the residual of (mix lua-interp-prog ast), run on no arguments, is the interpreter on ast.
;   P2: the compiler (mix of mix-prog on lua-interp-prog) on ast is that residual.
;   P3: the cogen (mix of mix-prog on mix-prog) on lua-interp-prog is that compiler.

(define fl-arith '((return ((binop add (int 1) (int 2))))))
(define fl-loop '((local (("i" none)) ((int 0)))
  (while (binop lt (name "i") (int 3)) ((assign ((lname "i")) ((binop add (name "i") (int 1))))))
  (return ((name "i")))))
(define fl-subjects (list (list 'arith fl-arith (list 3)) (list 'loop fl-loop (list 3))))

(define fl-run (fn (defs args) (mx-run-c defs (list (list) "x"))))
(define fl-comp (mx-mix mix-prog lua-interp-prog))
; One residual per subject: P1 runs it, P2 compares the compiler's residual with it.
(define fl-law (fn (sub)
  (let ((res (mx-mix lua-interp-prog (item sub 1))))
    (do
      (check (list 'lua-p1 (item sub 0)) (fl-run res (list)) (item sub 2))
      (check (list 'lua-p2 (item sub 0)) (mx-run-c fl-comp (list (item sub 1))) res)))))
(define fl-cogen (mx-mix mix-prog mix-prog))
(check 'lua-p3 (mx-run-c fl-cogen (list lua-interp-prog)) fl-comp)
(map fl-law fl-subjects)
