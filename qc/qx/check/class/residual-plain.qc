(data Residual (Residual (term (seq sym)) (lines (seq sym))))
(define (entry argv r) (-> (sym Residual) (seq sym)) (match r ((Residual term _) (%cons argv term))))
(entry (quote argv) (quote (let x x)))
