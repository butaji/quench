(define (starter-head exe) (-> ((-> () int)) (pair int int))
  (let ((head (part (exe) (%sub PAGES (place-of (%state) S-HEADER)) (%shl HEAD-WORDS 3))))
    (%cons (%get64 head 0) (%get64 head HEAD-OPS))))
