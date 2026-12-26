(define (note text) (-> (sym) (class note))
  (mkobj%n17 (quote ()) (%lift (quote note)) (%runs text)))
(note "value")
