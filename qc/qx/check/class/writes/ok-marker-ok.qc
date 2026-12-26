(define END (%cons (quote end) 0))
(define (step v) (if (%lt v 2) END (let ((b (%alloc 2))) (begin (%store b 0 v) b))))
(define (note v) (let ((b (step v))) (if (%eq? (%kind b) (quote ptr)) (%store b 1 v) 0)))
(note 3)
