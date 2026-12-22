; expect: () (zip walks two lists in step; both are walked, neither is searched)
(define (zip xs ys acc)
  (if (%null? xs) acc (zip (%cdr xs) (%cdr ys) (%cons (list (%car xs) (%car ys)) acc))))
(zip (quote (1 2)) (quote (a b)) (quote ()))
