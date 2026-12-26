(data Point (Point (x int) (y int)))
(define (moved p) (Point (%add 1 (%load p 0)) (%load p 1)))
(define (run task p) (let ((q ((%load task 0) p))) (%add (%load q 0) (%load q 1))))
