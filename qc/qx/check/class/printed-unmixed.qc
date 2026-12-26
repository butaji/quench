(data Mixed (Mixed (term (seq sym))))
(define (printed program) (-> (Mixed) (seq sym)) (match program ((Mixed t) t)))
(define (program) (-> () (seq sym)) (quote (let x x)))
(printed (program))
