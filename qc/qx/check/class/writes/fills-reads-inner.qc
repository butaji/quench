(fills note t)
(define (note t v) (let ((b (%car (%load t 0)))) (%store b 0 v)))
(define (go b) (note (make-block (%cons b 1)) 5))
(go (fill-block 1 0))
