(define (js-needs run) (-> (RunRec) (seq KeepIf))
  (let ((w (NeedWalk (quote ()) (quote ()) (quote ()) (quote ()) (quote ()))))
    (begin (need! w data-text "data" 0 (quote ())) (%load w 1))))
