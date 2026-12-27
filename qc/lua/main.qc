;; quench FILE.lua ARGS..             what gets hot is compiled while the program runs
;; quench --no-jit FILE.lua ARGS..    everything is interpreted
;; quench --mix FILE.lua ARGS..       everything is compiled before it runs
(use "lua/ops.qc")      ; first: its functions are ops of rows
(use "lua/lib.qc")
(def (main sp) (do (lua-start) (let (mixes (same-c (load8 sp 16) "--mix") cold (same-c (load8 sp 16) "--no-jit")) (do (store8 MIXES 0 mixes) (store8 HEAT 0 (if cold 0 1000)) (sys 231 (lua-file sp (+ 1 mixes cold)))))))
(def (same-c p t) (if (= p 0) 0 (rec go (i 0) (if (= i (load8 t 0)) (= (load1 (+ p i) 0) 0) (= (load1 (+ p i) 0) (load1 (+ t i) 8)) (go (+ i 1)) 0))))
