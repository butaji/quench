(define (first-word b) (let ((c (%cons 3 b))) (let ((a (%addr c))) (%peek a))))
(first-word 4)
