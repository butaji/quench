(define NAMES (let ((b (%alloc 1))) (begin (%store b 0 "one") b)))
(define (text? v) (%eq? (%kind v) (quote sym)))
(define (make) (let ((b (%alloc 1)) (v (%load NAMES 0))) (begin (if (text? v) (%store b 0 v) 0) b)))
(make)
