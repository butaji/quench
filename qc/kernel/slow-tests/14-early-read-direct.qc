(define (bump x)
  (let ((a (%add b 1)) (b x))
    (%add a b)))
(bump 3)
