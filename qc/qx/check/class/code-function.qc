(after openings/code.qc)
(define (made ps b) (-> ((seq sym) Code) Code) (list (quote fn) ps b))
(made (list (quote x)) 1)
