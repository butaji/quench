(data Mixed (Mixed (term data)))
(define (printed program) (-> (Mixed) data) (match program ((Mixed t) t)))
(define (program) (-> () data) (quote (let ((x 1)) x)))
(printed (program))
