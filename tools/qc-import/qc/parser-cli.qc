;; One bounded, fresh parse from stdin per process. A syntax rejection has
;; its own status. Allocation failures and other process errors stay distinct.
(use "runtime.qc")
(use "parser.qc")
(def INPUT-LIMIT (<< 1 22))
(room INPUT-BYTES (+ INPUT-LIMIT 1))
(def (input-count)
  (rec go (at 0)
    (let (n (sys 0 0 (+ INPUT-BYTES at) (- (+ INPUT-LIMIT 1) at)))
      (if (< n 0) -1 (> (+ at n) INPUT-LIMIT) -1 (= n 0) at (go (+ at n))))))
(def (parse-input p n)
  (let (len (rec go (i 0) (if (load1 (+ p i) 0) (go (+ i 1)) i)) goal (rt-from p len))
    (if (not (or (= goal (rt-sym "script")) (= goal (rt-sym "module")))) 64
      (let (tree (x-js-parse-whole (rt-from INPUT-BYTES n) (rt-sym "input.js") goal)
            tag (rt-car tree))
        (if (= tag (rt-sym "Script")) 0
          (and (= tag (rt-sym "error")) (= (rt-tag (rt-cdr tree)) K-STR))
            (do (rt-sys-out 2 (rt-cdr tree)) 2)
          92)))))
(def (main args)
  (if (!= (load8 args 0) 2) 64
    (let (n (input-count)) (if (< n 0) 93 (do (rt-reserve n) (x-init) (parse-input (load8 args 16) n))))))
