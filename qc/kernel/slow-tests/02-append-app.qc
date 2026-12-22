; expect: append-in-loop (collect copies acc with app in every pass)
(define (app xs ys) (if (%null? xs) ys (%cons (%car xs) (app (%cdr xs) ys))))
(define (collect xs acc) (if (%null? xs) acc (collect (%cdr xs) (app acc (list (%car xs))))))
(collect (quote (1 2 3)) (quote ()))
