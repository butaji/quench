(define (cx-len x line sc) (-> (Expr int Scope) Code)
  (let ((a (cx x sc)) (s (site-at line x sc)))
    (fn (env) (len-apply ((cx (if (%null? (a env)) x (%car (%cdr x))) sc) env) s))))
