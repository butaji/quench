(define (first-word b) (let ((a (%addr b))) (let ((c (%cons 1 2))) (%add (%peek a) (%car c)))))
(first-word (%cons 3 4))
