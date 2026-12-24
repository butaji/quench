(data (Names (made named)) (Names (rest items sym)))
(define (named n) (-> (int) (new Names)) (let ((v (fill-block n 0))) (if (%eq n 1) v (begin (let go ((i 0)) (if (%lt i n) (begin (%store v i "z") (go (%add i 1))) 0)) v))))
(%load (named 1) 0)
