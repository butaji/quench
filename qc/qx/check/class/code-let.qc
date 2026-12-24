(after openings/code.qc)
(define (made x e b) (-> (sym Code Code) Code) (list (quote let) (list (list x e)) b))
(made (quote x) 1 2)
