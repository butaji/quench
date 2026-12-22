(define (sum-two xs)
  (let ((a (%car xs)) (b (%car (%cdr xs))) (a (%car (%cdr (%cdr xs)))))
    (%add a b)))
(sum-two (quote (1 2 3)))
