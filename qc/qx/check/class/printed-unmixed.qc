(data Mixed (Mixed (term Term)))
(define (printed program) (-> (Mixed) Term) (match program ((Mixed t) t)))
(define (program) (-> () Term) (quote (let ((x 1)) x)))
(printed (program))
