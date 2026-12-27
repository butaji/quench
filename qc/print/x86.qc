;; X86-64-V3: one instruction at a time, written in front of the one before, because the printer walks from the last row to the first.
;; A PLACE is a number: 0..15 a register for words, 16..31 one for floats, NATIVE + n a word below rsp, VALUES + n a word on the stack of values.
(def RAX 0)
(def RDX 2)
(def RSP 4)
(def R15 15)      ; the first free word on the stack of values
(def FLOATS 16)
(def NATIVE 0x10000)
(def VALUES 0x20000)

;; Two texts: the usual way, and the rare ways that will lie behind it. Each grows downwards.
(def TEXT-SIZE (<< 1 24))
(room HOT TEXT-SIZE)
(room COLD TEXT-SIZE)
(room TEXT-AT 16)        ; where each begins now
(room SIDE 8)            ; which one is written: 0 or 8
(def (here-at) (load8 (+ TEXT-AT (load8 SIDE 0)) 0))

(room CODE-BYTES 32)
(room LENGTH 8)
(def (b x) (let (n (load8 LENGTH 0)) (store1 (+ CODE-BYTES n) 0 x) (store8 LENGTH 0 (+ n 1))))
(def (b4 x) (let (n (load8 LENGTH 0)) (store4 (+ CODE-BYTES n) 0 x) (store8 LENGTH 0 (+ n 4))))
(def (b8 x) (do (b4 x) (b4 (>> x 32))))
;; The instruction is complete: it goes in front. Gives where it begins.
(def (put-text)
  (let (n (load8 LENGTH 0) at (- (here-at) n))
    (store8 LENGTH 0 0)
    (store8 (+ TEXT-AT (load8 SIDE 0)) 0 at)
    (rec go (i 0) (if (< i n) (do (store1 (+ at i) 0 (load1 (+ CODE-BYTES i) 0)) (go (+ i 1)))))
    at))

(def (small v) (= (>>> (<< v 56) 56) v))
(def (word-4 v) (= (>>> (<< v 32) 32) v))
(def (rex w r m) (b (| 0x40 (<< w 3) (<< (& (>> r 3) 1) 2) (& (>> m 3) 1))))
(def (code op) (do (if (> op 255) (b 15)) (b op)))
(def (pair r m) (b (| 0xc0 (<< (& r 7) 3) (& m 7))))
(def (memory-at r base disp)
  (let (m (& base 7) short (small disp))
    (b (| (if short 0x40 0x80) (<< (& r 7) 3) m))
    (if (= m 4) (b 0x24))
    (if short (b disp) (b4 disp))))
;; op r, m    op above 255: behind 0x0f
(def (rr op r m) (do (rex 1 r m) (code op) (pair r m) (put-text)))
(def (rm w op r base disp) (do (rex w r base) (code op) (memory-at r base disp) (put-text)))
;; op /ext m, whole number
(def (ri ext m v)
  (do (rex 1 0 m) (if (small v) (do (b 0x83) (pair ext m) (b v)) (do (b 0x81) (pair ext m) (b4 v))) (put-text)))
(def (shift ext m n) (do (rex 1 0 m) (b 0xc1) (pair ext m) (b n) (put-text)))
(def (lea r base disp) (rm 1 0x8d r base disp))
;; r = base + index << scale + disp
(def (lea-sum r base index scale disp)
  (do (b (| 0x48 (<< (& (>> r 3) 1) 2) (<< (& (>> index 3) 1) 1) (& (>> base 3) 1)))
      (b 0x8d) (indexed r base index scale disp) (put-text)))
(def (indexed r base index scale disp)
  (let (short (small disp))
    (b (| (if short 0x44 0x84) (<< (& r 7) 3)))
    (b (| (<< scale 6) (<< (& index 7) 3) (& base 7)))
    (if short (b disp) (b4 disp))))
(def (load-word r v)
  (do
    (if (= v 0) (do (rex 0 r r) (b 0x33) (pair r r))
      (= (>> v 32) 0) (do (rex 0 0 r) (b (+ 0xb8 (& r 7))) (b4 v))
      (word-4 v) (do (rex 1 0 r) (b 0xc7) (pair 0 r) (b4 v))
      (do (rex 1 0 r) (b (+ 0xb8 (& r 7))) (b8 v)))
    (put-text)))
;; VEX: map 1 (0x0f) 2 (0x0f38) 3 (0x0f3a); pp 0 none 1 66 2 f3 3 f2
(def (vex map pp w r v m)
  (do (b 0xc4)
      (b (| (<< (^ (& (>> r 3) 1) 1) 7) 0x40 (<< (^ (& (>> m 3) 1) 1) 5) map))
      (b (| (<< w 7) (<< (^ (& v 15) 15) 3) pp))))
(def (vrr map pp w op r v m) (do (vex map pp w r v m) (b op) (pair r m) (put-text)))
(def (vrm pp op r base disp) (do (vex 1 pp 0 r 0 base) (b op) (memory-at r base disp) (put-text)))

(room FRESH-BYTES 8)     ; the lowest words of the frame: `fresh` rows and the saved r15
(def (place-base p) (if (< p VALUES) RSP R15))
(def (disp-of p) (if (< p VALUES) (- 0 (+ (load8 FRESH-BYTES 0) (* 8 (- (+ p 1) NATIVE)))) (* 8 (- p VALUES))))
;; What lies in place `from` goes to place `to`; from memory to memory over rdx.
(def (copy-place to from)
  (if (= to from) 0
    (and (>= to NATIVE) (>= from NATIVE)) (do (copy-place to RDX) (copy-place RDX from))
    (>= to NATIVE) (if (< from FLOATS) (rm 1 0x89 from (place-base to) (disp-of to)) (vrm 3 0x11 from (place-base to) (disp-of to)))
    (>= from NATIVE) (if (< to FLOATS) (rm 1 0x8b to (place-base from) (disp-of from)) (vrm 3 0x10 to (place-base from) (disp-of from)))
    (< to FLOATS) (if (< from FLOATS) (rr 0x8b to from) (vrr 1 1 1 0x7e from 0 to))
    (if (< from FLOATS) (vrr 1 1 1 0x6e to 0 from) (vrr 1 1 0 0x28 to 0 from))))
(def (zero-place p)
  (if (>= p NATIVE) (do (rex 1 0 (place-base p)) (b 0xc7) (memory-at 0 (place-base p) (disp-of p)) (b4 0) (put-text))
    (< p FLOATS) (load-word p 0)
    (vrr 1 1 0 0x57 p p p)))

;; LABELS and what still waits for an address. A label is the place of an instruction in one of the two texts.
(room LABELS (<< 1 20))
(room LABEL-COUNT 8)
(def (label) (let (n (load8 LABEL-COUNT 0)) (store8 LABEL-COUNT 0 (+ n 1)) (store8 (+ LABELS (* 8 n)) 0 0) n))
(def (label-at l) (load8 (+ LABELS (* 8 l)) 0))
(def (label-here l) (store8 (+ LABELS (* 8 l)) 0 (here-at)))
(def (label-new) (let (l (label)) (label-here l) l))
(room WAITING (<< 1 22))
(room WAITING-COUNT 8)
(def TO-LABEL 0)
(def TO-ADDRESS 1)
(def TO-FUNCTION 2)
(def TO-WORD 3)            ; a word with this value, laid behind the function's code
;; The last 4 bytes of the instruction at hand are the way from its end to there.
(def (far kind to)
  (let (at (do (b4 0) (put-text)) end (+ at (load8 WAITING-LENGTH 0)) n (load8 WAITING-COUNT 0) w (+ WAITING (* 24 n)))
    (store8 w 0 (- end 4)) (store8 w 8 kind) (store8 w 16 to) (store8 WAITING-COUNT 0 (+ n 1))))
(room WAITING-LENGTH 8)
(def (far-from kind to) (do (store8 WAITING-LENGTH 0 (+ (load8 LENGTH 0) 4)) (far kind to)))
(def (lea-far r kind to) (do (rex 1 r 0) (b 0x8d) (b (| 5 (<< (& r 7) 3))) (far-from kind to)))
(def (vload-far r v) (do (vex 1 3 0 r 0 0) (b 0x10) (b (| 5 (<< (& r 7) 3))) (far-from TO-WORD v)))
(def (same-text l) (and (label-at l) (u< (- (label-at l) (+ (if (load8 SIDE 0) COLD HOT) 1)) TEXT-SIZE)))
;; CC: the condition's number, or ALWAYS
(def ALWAYS 16)
(def (jump cc l)
  (let (way (- (label-at l) (here-at)))
    (if (and (same-text l) (< way 128)) (do (if (or way (!= cc ALWAYS)) (do (b (if (= cc ALWAYS) 0xeb (+ 0x70 cc))) (b way) (put-text))))
      (do (if (= cc ALWAYS) (b 0xe9) (do (b 15) (b (+ 0x80 cc)))) (far-from TO-LABEL l)))))
