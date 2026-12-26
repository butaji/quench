(sig gc-fins (-> () (seq (pair int int))))
(sig heap-ready! (-> () (seq (pair int int))))
(sig gc-new-fins (-> () (seq (pair int int))))
(define (main)
  (begin
    (let reg ((n 300000)) (if (%eq n 0) 0 (begin (heap-finalize! (%cons n n)) (reg (%sub n 1)))))
    (%eq (%add (len (heap-ready!) 0) (len (gc-new-fins) 0)) 300000)))
(main)
