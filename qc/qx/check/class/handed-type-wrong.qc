(define (asked m) (-> ((or (pair (lits ask) (pair (-> (int) (or int nil)) nil)) nil)) (or int nil)) (if (%null? m) m ((held (%cdr m)) 7)))
(define (held r) (-> ((pair (-> (int) (or int nil)) nil)) (-> (int) (or int nil))) (%car r))
(asked (%cons (quote ask) (%cons (fn (n) (if (%lt n 5) n (quote five))) (quote ()))))
