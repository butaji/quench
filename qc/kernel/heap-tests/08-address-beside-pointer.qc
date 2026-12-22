(define b (%alloc 2))
(define (both b i) (let ((a (%addr b))) (let ((c (%load b i))) (list (%kind a) (%kind b) (%peek (%add a 8)) c (%eq? (%ptr a) b)))))
(begin (%store b 0 7) (both b 0))
