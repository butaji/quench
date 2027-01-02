;; What was measured on x86-64. The rules are the same for all and ask for these names; every machine's file has all of them.
(def LANES 4)              ; rounds of a loop that one wide register holds; 1: they aren't put side by side
(def LINE-SHIFT 6)         ; code is brought in lines of 1 << this many bytes
(def MOST-STANDING 1800)   ; rows that code made while its program waits may have before calls in it are left closed. Without an end RayTrace in JavaScript gets one function of 147 KB
(def LONG-BITS 45)         ; a constant beyond 1 << this is added once per value; 31 makes the binary 45 KB smaller and runs without machine code 3 % longer
(def FETCH-SHIFT 5)        ; and read in pieces of 1 << this many
(def WALKED-PER-ROUND 4)  ; mix visits paid for by each observed loop round
(def SLOW-DIVISION 1)      ; a division of 64 bits takes longer than two products and the sums between them
(def SCAN-WIDE 0)
(def PACKS 1)             ; it has the packed operations (core/rows.qc)
