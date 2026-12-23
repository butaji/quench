(define (merge xs ys)
  (if (%null? xs) ys
      (if (%null? ys) xs (if (%lt (%car xs) (%car ys)) (%cons (%car xs) (merge (%cdr xs) ys)) (%cons (%car ys) (merge xs (%cdr ys)))))))
(define (odds xs) (if (%null? xs) xs (if (%null? (%cdr xs)) xs (%cons (%car xs) (odds (%cdr (%cdr xs)))))))
(define (sort xs) (if (%null? xs) xs (if (%null? (%cdr xs)) xs (merge (sort (odds xs)) (sort (odds (%cdr xs)))))))
(sort (quote (3 1 2)))
