;; What was chosen for macOS. As in on/linux.qc.
(def PAGE 16384)
(def FIRST-MEMORY (<< 1 44))   ; of a WebAssembly module: nothing may lie in the first 4 GB
(def VALUES-BYTES (<< 1 26))   ; up to the page that `stack-guarded` closes
(def WINDOW (<< 1 17))
(def HEADROOM (<< 1 19))
(def FILLING 4)            ; while nothing dies, so many halves of the live set more are allocated before the next collection
(def GROWTH-DISCOUNT (<< 1 22))
(def LIVE-AHEAD 1)
(def MAP-FIXED-ANON 0x1012)   ; MAP_PRIVATE | MAP_FIXED | MAP_ANON
(def (kept-window made) (min (& (+ made (>> PAGE 1)) (- 0 PAGE)) (>> WINDOW 1)))
(def (small-pieces on) 0)   ; its pages are what it gives
(def AROUND PAGE)
(def (pages-alone from end) 0)
