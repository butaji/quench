;; A FINISHED PROGRAM of modules that were read: the one way to a file that Lua and JS take (lua/compiler.qc, written-out), with nothing proven of it. What lies outside
;; the heap goes into the file as it is now: what stays, the cells, and the memories.
(use "wasm/heat.qc")
;; What is printed lies where the rows lay, so those are a copy: others still open the function. A number of the module that is also one of a function asks for none.
(closed (wasm-asked n)
  (if (and (>= n (load8 FIRST-LUA 0)) (fn-rows (fn n)))
      (let (mark (load8 OWN-AT 0) m (made) x (function))
        (do (clear-givens) (store8 RUNS-BOUND 0 0) (copy8 (fn x) (fn n) (/ FN 8)) (rows-to (fn x) own) (store8 WILL-OPEN 0 1) (store8 (fn n) CODE-WORD (printed x (fn n) m)) (store8 OWN-AT 0 mark)))
    (compile-asked n)))
;; Whoever is called by its number is asked for by no code.
(closed (wasm-say what p to)
  (do (if (= what ALL-SEEN) (rec go (n FIRST-OWN) (if (< n (made)) (do (if (load1 AS-VALUE n) (visit-value n)) (go (+ n 1))))))
      (objects-say what p to)))
(def (starts-from p n) (do (store8 (STARTS) 0 p) (store8 (STARTS) 8 n)))
;; How a finished program begins, and what it does first.
(closed (app-begun sp)
  (resumed 0) (store8 MORE-ROOTS 0 roots-listed) (stack-guarded (code-of frames-over) STACK-SIZE))
(closed (frames-over signal info) (exhausted))
(apart (wasm-finished app)
  (full-budgets!) (store8 NAN-BITS 0 1) (at-rest) (proves-nothing)
  (let (gap (load8 LIBRARY 0) start (do (open-all-rows) (forms-open) (state)))
    (outside-too STAYS-AT (load8 STAYS-NEXT 0) 4) (outside-too CELLS-AT (load8 CELLS-NEXT 0) 6) (outside-too (& (load8 CELLS-TOP 0) (- 0 PAGE)) (+ CELLS-AT CELLS-BYTES) 6)
    (rec go (i 0) (if (< i (vec-size MEMORIES)) (let (m (vec-get MEMORIES i)) (do (if (not (load8 DEFERS 0)) (outside-too (- m PAGE) (+ m (memory-bytes m)) 6)) (go (+ i 1))))))
    (written-out app wasm-asked gap start wasm-say)))
