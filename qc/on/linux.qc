;; What was measured on Linux. The rules are the same for all and ask for these names; every system's file has all of them.
(def PAGE 4096)
(def VALUES-BYTES (<< 1 30))   ; the stack of values
(def WINDOW (<< 1 17))     ; how much a program that collects often allocates at least between two collections
(def HEADROOM (<< 1 19))   ; what may be allocated beyond the live set before the next collection
(def GROWTH-DISCOUNT 0)
