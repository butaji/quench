(data (JSObject (made mkobj)) (JSObject (shape int) (proto nil) (cls sym) (data sym)))
(class note sym)
(define (mkobj%n17 proto cls data) (-> (nil sym sym) (new JSObject))
  (let ((v (%alloc 4))) (begin (%store v 0 0) (%store v 1 proto) (%store v 2 cls) (%store v 3 data) v)))
