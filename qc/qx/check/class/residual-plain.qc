(data Residual (Residual (term data) (lines data)))
(define (entry argv r) (-> (int Residual) data) (match r ((Residual term _) (%cons argv term))))
(entry 1 (quote (let ((x 1)) x)))
