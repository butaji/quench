(define (cx-len x line sc) (-> (Expr int Scope) Code)
  (let ((a (cx x sc)) (s (site-at line x sc)))
    (fn (env) (let ((v (a env))) (if (%eq? (%car x) (quote str)) (%byte-len (%car (%cdr x))) (len-apply v s))))))
