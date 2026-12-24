(define (cx-len x line sc) (-> (Expr int Scope) Code)
  (let ((a (cx x sc)) (s (site-at line x sc)))
    (fn (env) (let ((v (a env))) (begin (%store (mktable) T-META sc) (len-apply v s))))))
