(define (first-word b) (let ((c (%cons 1 2))) (let ((a (%addr b))) (%peek a))))
(first-word (%cons 3 4))
