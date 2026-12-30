(def JS 0)
(use "lua/compiler.qc")
(own "js/syntax.qc")   ; resolve shared parser names without exporting JS library entries
(def (main sp) (quench sp))
