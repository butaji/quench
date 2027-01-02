;; A FUNCTION FROM OUTSIDE, for who has modules in another language (wasm/script.qc): its rows pass all that it gets in WORDS-PASSED and hand its record to HOST-DOES, so
;; whoever calls sees a function like any other. The record: who is called 0, which the collector sees, its type 8.
(use "wasm/code.qc")
(room HOST-DOES 8)
(closed (host-called r x) val (val (call (load8 HOST-DOES 0) r)))
(def (root-range-of p n) (let (r (stays 16)) (do (store8 r 0 p) (store8 r 8 n) r)))
(apart (host-made id)
  (let (n (function-of id) f (fn n) h (cells 16) mark (load8 OWN-AT 0))
    (store8 h 8 id) (root-list-new (root-range-of h 1))
    (body-start f (type-at id)) (pass-words 0)
    (let (c (put-const (scratch 1) (int h)) r (scratch 3)) (put host-called r c c) (put O-RET 0 r 0))
    (finish f 0) (body-kept f) (store8 OWN-AT 0 mark)
    (store8 HOST-NEW 0 (int h)) n))
(room HOST-NEW 8)          ; the record of the newest one
