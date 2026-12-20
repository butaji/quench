;; legacy: mutates
; js2-dyn.qc: the run-time part of the staged interpreter's eval and Function. It is not one of the
; interpreter's sources (the specializer never sees it): a source that is parsed at run time runs in
; the interpreter's own definitions, the VM's globals, which are the same code as the residual calls
; (rule 10). Its entries: jt2-install-eval (the realm's eval and Function), jt2-eval-run.

(define (jt2-install-eval)
  (let ((f (es-fn-wrap-native (fn (this args) (jt2-eval-run (es-arg args 0) nil nil #f)) "eval" 1)))
    (do (rawset ES-R "js2-eval" f)
        (es-global-set "eval" f)
        (rawset (es-obj-get (es-global) "Function") ES-FN-CODE
                (fn (this args)
                  (let ((n (es-arg-len args)))
                    (let ((body (if (= n 0) "" (es-to-str (es-arg args (- n 1)))))
                          (params (es-join-params args 0 (- n 1) "")))
                      (jt2-eval-run (.. "(function anonymous(" params "\n) {\n" body "\n})") nil nil #f))))))))

; The completion value of the source v, a string (any other value is the value itself), run in the
; scope object scope (nil: none), with its var declarations on the object vars (nil: the global
; object), strict or not.
(define (jt2-eval-run v scope vars strict)
  (if (not (es-str? v))
      v
      (let ((stmts (get (js-parse v #f) 2)))
        (let ((root (list JT-FACTS #f #f (jt-assigned-walk stmts nil) #t)))
          (let ((env0 (if scope (jt-mark JT-WITH (cell scope JT-WITH #f) root) root)))
            (let ((env1 (if vars (jt-mark JT-VARS (cell vars JT-VARS #f) env0) env0)))
              (if (or strict (jt-strict? stmts 1))
                  (let ((env2 (jt2-eval-cells (jt-vars stmts nil) (jt-mark JT-STRICT #t env1))))
                    (with-return (fn (ret) (jt-scope-cells stmts 1 env2 #f ret nil nil ES-UNDEF))))
                  (do (jt2-eval-declare (jt-vars stmts nil) vars)
                      (with-return (fn (ret) (jt-scope-cells stmts 1 env1 (if vars vars #t) ret nil nil ES-UNDEF)))))))))))

; The var names of strict code: cells of their own, undefined.
(define (jt2-eval-cells ns env)
  (if (not ns)
      env
      (let ((c (cell ES-UNDEF (get ns 1) #t)))
        (jt2-eval-cells (get ns 2) (ic-extend env (get ns 1) c)))))

; The var names of sloppy code: undefined on the variable object, or on the global object.
(define (jt2-eval-declare ns vars)
  (if (not ns)
      nil
      (do (if vars
              (if (= (es-get-own-desc vars (get ns 1)) nil) (es-obj-set vars (get ns 1) ES-UNDEF) nil)
              (if (es-global-has (get ns 1)) nil (es-global-set (get ns 1) ES-UNDEF)))
          (jt2-eval-declare (get ns 2) vars))))
