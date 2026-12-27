;; quench FILE.lua ARGS..             what gets hot is compiled while the program runs
;; quench --no-jit FILE.lua ARGS..    everything is interpreted
;; quench --mix FILE.lua ARGS..       everything is compiled before it runs
(use "lua/ops.qc")      ; first: its functions are ops of rows
(use "lua/load.qc")
(use "core/hot.qc")
(open)                  ; it mixes its own functions with those of the program it runs
(def (main sp)
  (do (lua-start) (loaders)
    (let (mixes (same-c (load8 sp 16) "--mix") cold (same-c (load8 sp 16) "--no-jit") at (+ 1 mixes cold))
      (do (if mixes (store8 FIRST-OF-ALL 0 compile)) (if (not cold) (heats 1000))
        (if (>= at (load8 sp 0)) (do (sys 1 2 (+ "usage: quench FILE.lua ARGS..\n" 8) 30) 1) (lua-main sp at run-file))))))
(def (same-c p t) (if (= p 0) 0 (rec go (i 0) (if (= i (load8 t 0)) (= (load1 (+ p i) 0) 0) (= (load1 (+ p i) 0) (load1 (+ t i) 8)) (go (+ i 1)) 0))))
