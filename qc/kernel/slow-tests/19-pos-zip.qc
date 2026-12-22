(define (zip xs ys acc)
  (if (%null? xs) acc (zip (%cdr xs) (%cdr ys) (%cons (list (%car xs) (%car ys)) acc))))
(zip (quote (1 2)) (quote (a b)) (quote ()))
