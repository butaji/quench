(sig wrap (-> ((block int)) (pair (block int) int)))
(define (wrap b) (%cons b 1))
(define (go b) (let ((c (%alloc 1))) (begin (%store c 0 (%load (%car (wrap b)) 0)) (%load c 0))))
(go (let ((b (%alloc 1))) (begin (%store b 0 4) b)))
