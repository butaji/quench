(define (zip xs ys acc)
  (cond ((%null? xs) acc) ((%null? ys) acc) (else (zip (%cdr xs) (%cdr ys) (%cons (list (%car xs) (%car ys)) acc)))))
(zip (quote (1 2)) (quote (a b)) (quote ()))
