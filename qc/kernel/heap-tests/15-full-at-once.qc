(sig gc-st (-> (int) int))
(sig heap-full! (-> () int))
(define (main) (let* ((n (gc-st S-GCS)) (_ (heap-full!))) (%sub (gc-st S-GCS) n)))
(main)
