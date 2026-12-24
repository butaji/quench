(after openings/activated.qc)
(define (loose f as) (-> (sym (seq Code)) Code) (case f ((quote let fn if) (%exit 1)) (else `(,f ,@as))))
(%cons (loose (quote f) (list (added 1 2))) (called (quote g) (quote ())))
