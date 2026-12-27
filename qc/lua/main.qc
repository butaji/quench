;; quench FILE.lua ARGS..
(use "lua/lib.qc")
(def (main sp) (do (lua-start) (sys 231 (lua-file sp 1))))
