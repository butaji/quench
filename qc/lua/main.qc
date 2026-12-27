;; quench FILE.lua ARGS..
(use "lua/ops.qc")      ; first: its functions are ops of rows
(use "lua/lib.qc")
(def (main sp) (do (lua-start) (sys 231 (lua-file sp 1))))
