(define (names) (let ((b (%alloc 1))) (begin (%store b 0 "one") b)))
(define NAMES (names))
(define (make) (let ((b (%alloc 1)) (v (%load NAMES 0))) (begin (if (%eq? (%kind v) (quote sym)) (%store b 0 v) 0) b)))
(make)
