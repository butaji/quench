;; What was measured on Linux. The rules are the same for all and ask for these names; every system's file has all of them.
(def PAGE 4096)
(def HEADROOM (<< 1 19))   ; what may be allocated beyond the live set before the next collection
