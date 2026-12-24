(define (cx-len x line sc) (-> (Expr int Scope) Code)
  (let ((a (cx x sc)))
    (fn (env) (%cons x (a env)))))
