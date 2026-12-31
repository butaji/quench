(use "qx/reach.qc")
;; Spend at most one byte per 64 block bytes on avoiding split runs.
(def (room-in-file bytes bad)
  (if bad
    (let (end (code-space 0) pad (- (whole-loops bad end) end))
      (if (<= (<< pad 6) bytes) (code-space pad))))
  (code-space bytes))
(def (other-segment) 0)
;; Copy exactly n bytes. QX selects the widest pair with no tail.
(def (copy-loop p n)
  (let (wide (= (& n 16) 0))
    (store4 p 0 (if wide 0xacc10560 0xa8c10560))   ; ldp q0,q1 or x0,x1 from x11
    (store4 p 4 (if wide 0xac810580 0xa8810580))   ; stp q0,q1 or x0,x1 to x12
    (store4 p 8 (if wide 0xf10081ad 0xf10041ad))   ; subs x13,x13,step
    (store4 p 12 0x54ffffa1)))                     ; b.ne -12
;; Texts and fixed objects precede the live heap. Leave offset zero for the unreached mark.
(def (packed gap after state end)
  (let (at (behind-table) texts (items-placed at gap text-bytes (+ at 8))
        live (items-placed after state object-bytes texts) limit (items-placed state end object-bytes live)
        bytes (- limit at) data (own (& (+ bytes 15) -16)))
    (store8 data 0 0)
    (if (& bytes 8) (store8 (+ data bytes) 0 0))
    (put-items gap after end (- data at))
    (store8 (fn 0) 48 limit) (store8 (fn 0) 56 live) (store8 (fn 0) 8 limit)
    data))
;; Two halfwords for number and arity, one word for notes and one for the offset. Code space is bounded at 2^28 bytes.
(def ENTRY-BYTES 12)
;; Only visit marked functions. In an open image blocks-kept retains every entry as a record.
(def (next-record n end)
  (rec go (i n)
    (if (or (= i end) (load1 (+ RECORD-USE i) 0)) i
      (go (+ i (if (and (<= (+ i 8) end) (= (load8 (+ RECORD-USE i) 0) 0)) 8 1))))))
;; Only a function used as a value needs its entry at startup. Direct calls are linked.
;; Open records keep the other code offsets plus one until mix asks for the rows.
(closed (image-table entries open)
  (rec go (from FIRST-OWN p entries dest (fn FIRST-OWN))
    (let (n (next-record from (made)))
      (if (= n (made))
        (do (if open (store4 (fn 1) 16 (- dest (fn FIRST-OWN))))
            (store8 p 0 0) (store4 p 8 0) (let (bytes (+ (- p entries) ENTRY-BYTES)) (own bytes) bytes))
        (let (f (fn n) at (lies-at n) offset (- at (code-base)) early (and at (entry-needed n)))
          (if early (do (store2 p 0 n) (store2 p 2 (fn-params f)) (store4 p 4 (fn-notes f)) (store4 p 8 offset)))
          (let (p (if early (+ p ENTRY-BYTES) p))
            (if (not open) (go (+ n 1) p dest)
              ;; Slide records down in place. Closed functions have no rows or row count.
              (let (dest (if (!= from n) (do (store8 dest 0 (* (- from n) 2)) (+ dest 8)) dest)
                    loc (if (and at (not early)) (+ offset 1) 0))
                (if (fn-rows f)
                  (do (store8 f 24 loc) (copy8 dest f 8) (go (+ n 1) p (+ dest FN)))
                  (let (wide (and (= (fn-lo f) LOWEST) (= (fn-hi f) HIGHEST)) cw (fn-constants f) has-w (!= cw 0) base-sz (- 32 (<< wide 4)))
                    (store4 dest 0 (| 1 (<< loc 1) (<< has-w 29) (<< wide 30) (<< (& (load4 f 32) KEEPS-LAYOUTS) 6)))
                    (store4 dest 4 (load4 f 36))
                    (copy8 (+ dest 8) (+ f 40) (- 3 (<< wide 1)))
                    (if has-w (store8 (+ dest base-sz) 0 cw))
                    (go (+ n 1) p (+ dest base-sz (<< has-w 3)))))))))))))
