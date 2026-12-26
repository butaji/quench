(define (squares-of xs)
  (let loop ((ys xs) (acc (quote ())))
    (if (%null? ys) acc (loop (%cdr ys) (snoc acc (%mul (%car ys) (%car ys)))))))
(squares-of (quote (1 2 3)))
