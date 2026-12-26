(data Mixed (Mixed (term data)))
(define (made program) (-> (data) Mixed) (Mixed program))
(define (opened program) (-> (Mixed) data) (match program ((Mixed t) t)))
(opened (made (quote (let ((x 1)) x))))
