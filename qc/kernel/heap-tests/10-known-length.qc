(define (slot n) (let ((b (%alloc 8))) (begin (%store b 0 n) (%add (%load b 0) (%rem (%add n 9) (%len b))))))
(define (same n) (let ((b (%alloc 8))) (%eq? (%len b) n)))
(define (pack n) (let ((b (%alloc 8))) (%cons (%len b) n)))
(%cons (%eq (slot 4) 9) (%cons (same 8) (%cons (%eq (%car (pack 1)) 8) (quote ()))))
