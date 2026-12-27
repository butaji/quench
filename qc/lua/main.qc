;; quench FILE.lua ARGS..
(use "lua/ops.qc")      ; first: its functions are ops of rows
(use "lua/lib.qc")
(def (main sp) (do (lua-start) (let (mixes (same-c (load8 sp 16) "--mix")) (do (store8 MIXES 0 mixes) (sys 231 (lua-file sp (+ 1 mixes)))))))
(def (same-c p t) (if (= p 0) 0 (rec go (i 0) (if (= i (load8 t 0)) (= (load1 (+ p i) 0) 0) (= (load1 (+ p i) 0) (load1 (+ t i) 8)) (go (+ i 1)) 0))))
