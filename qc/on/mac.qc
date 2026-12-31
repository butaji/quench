;; What was chosen for macOS. As in on/linux.qc.
(def PAGE 16384)
(def VALUES-BYTES (<< 1 26))   ; up to the page that `stack-guarded` closes
(def WINDOW (<< 1 14))
(def HEADROOM (<< 1 16))
(def GROWTH-DISCOUNT (<< 1 22))
