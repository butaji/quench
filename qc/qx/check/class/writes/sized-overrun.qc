(data (Vec (made make)) (Vec (rest items int)))
(define (make n) (-> (int) (new Vec))
  (let ((v (%alloc n))) (begin (let fill ((i 0)) (if (%lt i n) (begin (%store v i (%add i 7)) (fill (%add i 1))) 0)) v)))
(let ((v (make 1))) (%store v 1 8))
