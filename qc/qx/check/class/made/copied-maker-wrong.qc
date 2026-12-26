(define (note text) (-> (sym) (class note))
  (mkobj%n17 (quote ()) (%lift (quote note)) (%runs 1)))
(note "value")
