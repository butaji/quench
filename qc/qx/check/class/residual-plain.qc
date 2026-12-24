(data Residual (Residual (lang sym) (term data)))
(define (entry r) (-> (Residual) data) (match r ((Residual _ term) term)))
(entry (quote (let ((x 1)) x)))
