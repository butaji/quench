;; Image policy. QX binds these constants when it builds the tools and the runtime.
;; First pack blocks with all these notes. Defer blocks with any of these flags.
(def FIRST-NOTES MEMBER)
(def DEFER-FLAGS INWARD)

;; Maximum work left by opening a block, in rows.
(def MOST-OPEN 28)
(def MOST-ASKING 80)       ; a question to the language or a call outside loops
(def MOST-ENTERED 400)     ; a bound function or step
(def MOST-FOR-NUMBER 20)   ; recursive specialization on a number
(def MOST-LOOP-ROWS 500)   ; work spent unfolding a known loop
(def MOST-ROUND 64)        ; a round whose number isn't known; with 80 the largest compile of Queens takes 170 KB more
(def MOST-ROWS 300)        ; stop opening calls when the caller reaches this size

;; Version limits and the minimum score for compiling a block.
(def MOST-VERSIONS 64)  ; versions per function
(def MOST-WAYS 6)  ; rounds of propagation
(def MOST-NUMBERED 32)  ; versions bound to a number
(def WORTH 500)  ; entries plus loop rounds
(def SMALL-BLOCK 40)  ; rows covered by WORTH
(def COST-PER-ROW 30) ; minimum score per row for larger blocks
(def LOOP-FUEL 8192)  ; rounds until a running loop is compiled

;; Heap blocks, in bytes. The collector still covers survivors and the pending request.
(def INITIAL (<< 1 14))
(def HEADROOM (<< 1 19))   ; extra allocation above the live set (64 KB: aot DeltaBlue 21 % more memory, 13 % slower)
(def THREAD-WORTH 8192)   ; charge per live thread
(def SPACE-SIZE (<< 1 26)) ; initial virtual reservation per space

;; Runtime blocks selected by qx (defaults) or aot (from program facts).
(def B-REGION -3)   ; per-round region allocation
(def B-THREADS -4)  ; coroutine/thread GC scanning
(def (default-blocks what) (if (= what B-THREADS) 1 0))
