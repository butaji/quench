(define (zip xs ys acc)
  (if (if (%null? xs) #t (%null? ys)) acc (zip (%cdr xs) (%cdr ys) (%cons (list (%car xs) (%car ys)) acc))))
(zip (quote (1 2)) (quote (a b)) (quote ()))
