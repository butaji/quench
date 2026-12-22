(define (first-word b) (let ((a (%addr b))) (let ((c (%cons 1 2))) (%peek a))))
(first-word (%cons 3 4))
