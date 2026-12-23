(data (Vec (made make)) (Vec (rest items int)))
(define (make n) (-> (int) (new Vec))
  (let ((v (%alloc n))) (begin (let fill ((i 0)) (if (%lt i n) (begin (%store v i 7) (fill (%add i 1))) 0)) (let ((v (%alloc 0))) v))))
(let ((v (make 1))) (%store v 0 8))
