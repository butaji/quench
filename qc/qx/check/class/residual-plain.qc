(data Residual (Residual (term Term) (lines Term)))
(define (entry argv r) (-> (int Residual) Term) (match r ((Residual term _) (%cons argv term))))
(entry 1 (quote (let ((x 1)) x)))
