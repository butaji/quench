;; What was measured on x86-64. The rules are the same for all and ask for these names; every machine's file has all of them.
(def LANES 4)              ; rounds of a loop that one wide register holds; 1: they aren't put side by side
(def STRIDE-SHIFT 0)       ; stores at equal distances go in batches of 1 << this many; 0: one by one
(def LINE-SHIFT 6)         ; code is brought in lines of 1 << this many bytes
(def FETCH-SHIFT 5)        ; and read in pieces of 1 << this many
