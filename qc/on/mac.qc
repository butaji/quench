;; What was chosen for macOS. As in on/linux.qc.
(def PAGE 16384)
(def VALUES-BYTES (<< 1 26))   ; up to the page that `stack-guarded` closes
(def WINDOW (<< 1 14))
(def HEADROOM (<< 1 16))
(def GROWTH-DISCOUNT (<< 1 22))
(def LIVE-AHEAD 1)
(def (kept-window made) (& (+ made (>> PAGE 1)) (- 0 PAGE)))
