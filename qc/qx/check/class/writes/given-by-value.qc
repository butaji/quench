(define START (fill-block 1 0))
(define (steps) (%cons (fn () START) (quote ())))
(define (note v) (%store ((%car (steps))) 0 v))
(note 3)
