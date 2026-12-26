(define (empty? b) (-> (block) truth) (%null? (%peek (%add (%addr b) 8))))
(if (empty? (let ((b (%alloc 1))) (begin (%store b 0 7) b))) 1 0)
