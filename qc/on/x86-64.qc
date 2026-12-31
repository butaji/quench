;; What was measured on x86-64. The rules are the same for all and ask for these names; every machine's file has all of them.
(def LANES 4)              ; rounds of a loop that one wide register holds; 1: they aren't put side by side
(def LINE-SHIFT 6)         ; code is brought in lines of 1 << this many bytes
(def MOST-STANDING 1500)   ; rows that code made while its program waits may have before calls in it are left closed. Without an end RayTrace in JavaScript gets one function of 147 KB
(def FETCH-SHIFT 5)        ; and read in pieces of 1 << this many
