(define START (%alloc 1))
(define (steps) (%cons (fn () START) (quote ())))
(define (note v) (%store ((%car (steps))) 0 v))
(note 3)
