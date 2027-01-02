;; BYTES, for all who read parts of a word or move many: WebAssembly's memories and JavaScript's typed arrays.
(def (sx x bits) (let (k (- 64 bits)) (>>> (<< x k) k)))
;; Many bytes: whole words from the side where nothing is lost that is still to be read. What is left at the other side is read before anything is written.
(closed (bytes-moved to from n)
  (if (>= n 8)
      (if (u< (- (int to) (int from)) n)
          (let (first (load8 from 0)) (do (rec go (n n) (if (> n 8) (do (store8 (+ to (- n 8)) 0 (load8 (+ from (- n 8)) 0)) (go (- n 8))))) (store8 to 0 first)))
        (let (last (load8 (+ from (- n 8)) 0)) (do (rec go (i 0) (if (< (+ i 8) n) (do (store8 (+ to i) 0 (load8 (+ from i) 0)) (go (+ i 8))))) (store8 (+ to (- n 8)) 0 last))))
    (>= n 4) (let (first (load4 from 0) last (load4 (+ from (- n 4)) 0)) (do (store4 to 0 first) (store4 (+ to (- n 4)) 0 last)))
    (if n (let (first (load1 from 0) middle (load1 (+ from (>> n 1)) 0) last (load1 (+ from (- n 1)) 0))
      (do (store1 to 0 first) (store1 (+ to (>> n 1)) 0 middle) (store1 (+ to (- n 1)) 0 last))))))
