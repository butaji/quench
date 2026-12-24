(after openings/activated.qc)
(define (past a b) (-> (Code Code) Code) `(%shl ,a ,b))
(%cons (past 1 (added 1 (called (quote f) (list 2)))) 0)
