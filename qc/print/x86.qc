(use "print/places.qc")
(def PAGE 4096)
(def (flush-exec from size) 0)
(def FLOATS 16)
(def KEEPS-FLOAT 31)       ; the constant that is kept, once more: it is what a float and its word differ by
(def FREE-FLOATS (<< 0x7ffc FLOATS))
(def RAX RESULT)
;; X86-64-V3: one instruction at a time, written in front of the one before, because the printer walks from the last row to the first.
(room INS-BYTES 32)
(room LENGTH 8)
(def (b x) (let (n (load8 LENGTH 0)) (store1 (+ INS-BYTES n) 0 x) (store8 LENGTH 0 (+ n 1))))
(def (b4 x) (let (n (load8 LENGTH 0)) (store4 (+ INS-BYTES n) 0 x) (store8 LENGTH 0 (+ n 4))))
(def (b8 x) (do (b4 x) (b4 (>> x 32))))
;; The instruction is complete: it goes in front. Gives where it begins.
(def (put-text)
  (let (n (load8 LENGTH 0) at (advance-text n))
    (store8 LENGTH 0 0)
    (rec go (i 0) (if (< i n) (do (store1 (+ at i) 0 (load1 (+ INS-BYTES i) 0)) (go (+ i 1)))))
    (let (w (load8 UNPLACED 0)) (if w (do (store8 w 0 (+ (load8 w 0) at)) (store8 UNPLACED 0 0))))
    at))

;; The prefix says nothing if it has no bits, but for the lowest byte of registers 4 to 7.
(def (rex-bits bits byte) (if (or bits byte) (b (| 0x40 bits))))
(def (rex w r m) (rex-bits (| (<< w 3) (<< (& (>> r 3) 1) 2) (& (>> m 3) 1)) 0))
(def (code op) (do (if (> op 255) (b 15)) (b op)))
(def (pair r m) (b (| 0xc0 (<< (& r 7) 3) (& m 7))))
(def (memory-at r base disp)
  (let (m (& base 7))
    (b (| (distance-form base disp) (<< (& r 7) 3) m))
    (if (= m 4) (b 0x24))
    (distance base disp)))
;; How far behind the base: nothing, which can't be said of registers 5 and 13, one byte or four.
(def (distance-form base disp) (if (= disp 0) (if (= (& base 7) 5) 0x40 0) (small disp) 0x40 0x80))
(def (distance base disp) (case (distance-form base disp) 0 0 0x40 (b disp) (b4 disp)))
;; op r, m    op above 255: behind 0x0f
(def (rr op r m) (do (rex 1 r m) (code op) (pair r m) (put-text)))
(def (rm w op r base disp) (do (rex w r base) (code op) (memory-at r base disp) (put-text)))
;; op /ext m, whole number
(def (ri ext m v)
  (do (rex 1 0 m) (if (small v) (do (b 0x83) (pair ext m) (b v)) (do (b 0x81) (pair ext m) (b4 v))) (put-text)))
(def (shift ext m n) (do (rex 1 0 m) (b 0xc1) (pair ext m) (b n) (put-text)))
(def (lea r base disp) (rm 1 0x8d r base disp))
(def (index-fits i n k) (u< k 4))
(def (lea-sum r base index scale)
  (do (b (| 0x48 (<< (& (>> r 3) 1) 2) (<< (& (>> index 3) 1) 1) (& (>> base 3) 1)))
      (b 0x8d) (indexed r base index scale 0) (put-text)))
(def (indexed r base index scale disp)
  (do
    (b (| 4 (distance-form base disp) (<< (& r 7) 3)))
    (b (| (<< scale 6) (<< (& index 7) 3) (& base 7)))
    (distance base disp)))
(def (load-word r v) (if (near v) (lea-far r TO-ADDRESS v) (load-number r v)))
(def (load-number r v)
  (let (k (- v (kept-constant)))
    (if (small k) (lea r KEEPS-CONSTANT k)
      (do
        (if (= v 0) (do (rex 0 r r) (b 0x33) (pair r r))
          (= (>> v 32) 0) (do (rex 0 0 r) (b (+ 0xb8 (& r 7))) (b4 v))
          (word-4 v) (do (rex 1 0 r) (b 0xc7) (pair 0 r) (b4 v))
          (do (rex 1 0 r) (b (+ 0xb8 (& r 7))) (waits TO-WHOLE v 0) (b8 v)))
        (put-text)))))
;; VEX: map 1 (0x0f) 2 (0x0f38) 3 (0x0f3a); pp 0 none 1 66 2 f3 3 f2
(def (vex map pp w r v m)
  (do (b 0xc4)
      (b (| (<< (^ (& (>> r 3) 1) 1) 7) 0x40 (<< (^ (& (>> m 3) 1) 1) 5) map))
      (b (| (<< w 7) (<< (^ (& v 15) 15) 3) pp))))
(def (vrr map pp w op r v m) (do (vex map pp w r v m) (b op) (pair r m) (put-text)))
(def (vrm pp op r base disp) (do (vex 1 pp 0 r 0 base) (b op) (memory-at r base disp) (put-text)))

;; What lies in place `from` goes to place `to`; from memory to memory over rdx.
(def (pair-copy to1 from1 to2 from2) 0)
(def (pair-zero p) 0)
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

;; The next 4 bytes of the instruction at hand are the way from its end to there; BEHIND bytes follow them.
(room UNPLACED 8)
(def (far kind to behind) (do (waits kind to behind) (b4 0)))
(def (waits kind to behind) (store8 UNPLACED 0 (add-wait (load8 LENGTH 0) kind to behind)))
(def (rip-rel r kind to behind) (do (b (| 5 (<< (& r 7) 3))) (far kind to behind)))
(def (lea-far r kind to) (do (rex 1 r 0) (b 0x8d) (rip-rel r kind to 0) (put-text)))
(def (vload-far r v) (do (vex 1 3 0 r 0 0) (b 0x10) (rip-rel r TO-WORD v 0) (put-text)))
(def (same-text l) (and (label-at l) (= (text-with (label-at l)) (load8 SIDE 0))))
(def (jump cc l)
  (let (way (- (label-at l) (here-at)) n (load8 JUMPS 0) near (and (same-text l) (< way 128)) short (or near (load1 (+ SHORT n) 0)))
    (store8 JUMPS 0 (+ n 1)) (note-jump cc l (here-at) (if short 2 (= cc ALWAYS) 5 6))
    (if short (do (b (if (= cc ALWAYS) 0xeb (+ 0x70 cc))) (if (not near) (waits TO-NEAR l 0)) (b way))
      (do (if (= cc ALWAYS) (b 0xe9) (do (b 15) (b (+ 0x80 cc)))) (far TO-LABEL l n)))
    (put-text)))
;; A jump back is printed before the place that it goes to. So the first print of a function tells which of them are SHORT, by their number, and the
;; second one prints those in 2 bytes. Gives 1 if there are any.
(room SHORT 65536)
(def (short-jumps)
  (rec go (i 0 some 0)
    (if (= i (load8 WAITING-COUNT 0)) some
      (let (w (wait-at i) short (and (= (load4 w 8) TO-LABEL) (comes-short (load8 w 0) (label-at (load8 w 16)))))
        (do (if short (store1 (+ SHORT (load8 w 24)) 0 1)) (go (+ i 1) (| some short)))))))
(def (comes-short from to) (and (= (text-with to) (text-with from)) (small (- to (+ from 4)))))
(def (first-print) (clear-bytes SHORT (load8 JUMPS 0)))
(def (jump-size) (if (= (load1 (here-at) 0) 0xeb) 2 5))
(def (waits-here) (and (load8 WAITING-COUNT 0) (= (load8 (wait-at (- (load8 WAITING-COUNT 0) 1)) 0) (+ (here-at) 1))))

(def (memory-bits r) (| (<< (& (>> r 3) 1) 2) (if (= (load8 MEMORY 0) NOWHERE) 0 (| (if (= (load8 MEMORY 8) NOWHERE) 0 (<< (& (>> (load8 MEMORY 8) 3) 1) 1)) (& (>> (load8 MEMORY 0) 3) 1)))))
(def (memory-form r behind)
  (let (base (load8 MEMORY 0) index (load8 MEMORY 8) disp (load8 MEMORY 24))
    (if (= base NOWHERE) (rip-rel r TO-ADDRESS disp behind)
      (= index NOWHERE) (memory-at r base disp)
      (indexed r base index (load8 MEMORY 16) disp))))
(def (mem w op r behind) (do (rex-bits (| (<< w 3) (memory-bits r)) (and (= op 0x88) (> r 3))) (code op) (memory-form r behind)))
;; vmovsd: 0x10 from memory, 0x11 to it
(def (vmem op r) (vmem-as 0x7b op r))
(def (vmem-as how op r)
  (let (bits (memory-bits r)) (b 0xc4) (b (| (<< (^ bits 7) 5) 1)) (b how) (b op) (memory-form r 0) (put-text)))
;; Two or four words at once, that many words behind MEMORY. vmovdqu: 0x6f from memory, 0x7f to it.
(def (at-once op words behind)
  (let (disp (load8 MEMORY 24)) (store8 MEMORY 24 (+ disp (* 8 behind))) (vmem-as (if (= words 4) 0x7e 0x7a) op FLOATS) (store8 MEMORY 24 disp)))
(def WIDEST 4)
(def (print-zeros a n count i)
  (let (words (if (>= count 4) 4 2))
    (choose-address a n i 0)
    (rec go (left count) (if (> left 0) (let (at (max 0 (- left words))) (do (at-once 0x7f words at) (go at)))))
    (vrr 1 1 0 0xef FLOATS FLOATS FLOATS)
    (address-ready)))
(def (print-copy to m from n i)
  (do (choose-address to m i 0) (at-once 0x7f 4 0) (address-ready)
      (choose-address from n (- i 4) 0) (at-once 0x6f 4 0) (address-ready)
      1))

(def (stack-call print x bytes) (do (if bytes (ri 0 RSP bytes)) (call print x) (if bytes (ri 0 RSP (- 0 bytes)))))
(def (call-near n) (do (b 0xe8) (far TO-FUNCTION n 0) (put-text)))
(def (jump-near n) (do (b 0xe9) (far TO-FUNCTION n 0) (put-text)))
;; rax = number of the function; rdx is free
(def CALL-INDEX RAX)
;; EXT 4 jumps instead; the number lies in register P, which nobody needs any more.
(def (call-table ext p) (do (rex-bits (<< (>> p 3) 1) 0) (b 0xff) (b (| 0x44 (<< ext 3))) (b (| (<< (& p 7) 3) RDX)) (b 24) (put-text) (lea-far RDX TO-ADDRESS (table)) (shift 4 p 6)))
(def (call-place ext n) (do (b 0xff) (rip-rel ext TO-ADDRESS (+ (table) (<< n 6) 24) 0) (put-text)))

(def (bytes3 x) (do (b x) (b (>> x 8)) (b (>> x 16)) (put-text)))
;; It leaves where to go on, r15, and the catch around it.
(def CAUGHT-VALUES 8)
(def (catch-call x)
  (do
    (bytes3 0x10428f)                                       ; pop [rdx+16]
    (lea-far RDX TO-ADDRESS (table))
    (vrr 1 1 1 0x6e KEEPS-FLOAT 0 KEEPS-CONSTANT)           ; Linux clears it before it calls a handler
    (b 0x41) (b 0x5f) (put-text)                            ; pop r15          <- a throw comes here
    (ri 0 RSP 8)                                            ; add rsp, 8
    (b 0xff) (b 0x54) (b 0x02) (b 24) (put-text)            ; call [rdx+rax+24]
    (rm 1 0x89 RSP RDX 16)                                  ; mov [rdx+16], rsp
    (b 0x51) (put-text)                                     ; push rcx
    (b 0x48) (b 0x8d) (b 0x0d) (b4 13) (put-text)           ; lea rcx, [there]
    (rec go (k 1) (if (< k 8) (do (if (!= k 2) (load-word (argument-place k) 0)) (go (+ k 1)))))
    (b 0x41) (b 0x57) (put-text)                            ; push r15
    (bytes3 0x1072ff)                                       ; push [rdx+16]
    (lea-far RDX TO-ADDRESS (table))
    (shift 4 RAX 6)))

(def (print-throw r)
  (do (all-die)
      (b 0xc3) (put-text)
      (rm 1 0x8b RSP RDX 16)
      (lea-far RDX TO-ADDRESS (table))
      (passed-over (row-a r) RAX 0)))

;; CONDITIONS: number of the machine's condition, + 32: the two operands change places, + 64: also not when they can't be ordered.
(def (condition op) (case op 36 4 37 12 38 2 46 39 47 35 45 68 -1))
;; A constant stands second, where it needs no register.
(def (constant-first a b) (and (fixed a) (word-4 (constant-of a)) (not (fixed b))))
(def (condition-of op a b) (if (and (whole-test op) (constant-first a b)) (case op 36 4 37 15 7) (condition op)))

;; An operation of register r and the word v, which lies behind the code.
(def (with-word op r v) (do (rex 1 r 0) (code op) (b (| 5 (<< (& r 7) 3))) (far TO-WORD v 0) (put-text)))
;; Compares a and b for test op; flags are set.
(def (compare op a b i)
  (if (whole-test op)
      (if (constant-first a b) (compare op b a i)
        (and (fixed b) (word-4 (constant-of b)))
          (let (p (find-place a RAX -1 0 0)) (if (= (constant-of b) 0) (rr 0x85 p p) (ri 7 p (constant-of b))) (ready a p RAX))
        (and (fixed b) (not (is-kept (constant-of b)))) (let (p (find-place a RAX -1 0 0)) (with-word 0x3b p (constant-of b)) (ready a p RAX))
        (let (p (find-place a RAX -1 0 0) q (find-place b RDX -1 0 (bit-of a))) (rr 0x3b p q) (ready a p RAX) (ready b q RDX)))
    (let (over (!= op 45) x (if over b a) y (if over a b) p (float-place x FLOATS -1 0 0 i) q (float-place y (+ FLOATS 1) -1 0 (bit-of x) i))
      (vrr 1 1 0 0x2e p 0 q) (float-ready x p FLOATS i) (float-ready y q (+ FLOATS 1) i))))
;; A word that only this row reads, as a float, is loaded where floats lie.
(def (loaded-float x i) (let (at (if (or (fixed x) (= (its-kind x) NUM)) -1 (loaded-for x i))) (if (and (>= at 0) (> (its-op at) 18)) at -1)))
(def (float-place x s hint avoid locked i) (if (>= (loaded-float x i) 0) s (find-place x s hint avoid locked)))
(def (float-ready x p s i) (let (at (loaded-float x i)) (if (< at 0) (ready x p s) (load-float s at i))))
(def (load-float to at i) (do (choose-address (row-a (its-row at)) (row-b (its-row at)) i 0) (vmem 0x10 to) (address-ready)))
(def FREE-WORDS 0x3fea)
(def SPARE-WORDS 0x3008)
;; This register always holds the program's AT-HAND, (fn 0) 24.
(def KEEPS-CONSTANT 14)
(def (cheap-constant v) (u< (if (< v 0) (- 0 v) v) 2147483648))
(def (fixed-reg v) (if (is-kept v) KEEPS-CONSTANT -1))
(def (is-kept v) (= v (kept-constant)))
;; Are all of the highest bits of a word set? That is one comparison with the lowest such word.
(def (highest-bits op r i)
  (and (= op 36) (fixed (row-b r)) (not (fixed (row-a r)))
    (let (at (sum-of (row-a r) i) s (its-row at)) (and (>= at 0) (= (row-op s) 34) (fixed (row-b s)) (= (constant-of (row-b r)) (>> -1 (constant-of (row-b s))))))))
;; Jumps to label l when register c, read by the row behind row i, is 0 (WHEN 0) or not 0 (WHEN 1). The jump is printed before places for
;; the operands are chosen: what is loaded again for them stands in front of it, on both ways.
(def (branch-on c when l r op i)
  (if (highest-bits op r i)
      (let (s (its-row (sum-of (row-a r) i)) p (find-place (row-a s) RAX -1 0 0) v (<< (constant-of (row-b r)) (constant-of (row-b s))) kept (is-kept v))
        (jump (if when 3 2) l) (rr 0x3b p (if kept KEEPS-CONSTANT RDX)) (if (not kept) (load-word RDX v)) (ready (row-a s) p RAX))
    (whole-test op) (do (jump (^ (condition-of op (row-a r) (row-b r)) (not when)) l) (compare op (row-a r) (row-b r) i))
    (or (= op 46) (= op 47)) (do (jump (^ (& (condition op) 15) (not when)) l) (compare op (row-a r) (row-b r) i))
    (= op 45) (let (unlike (if when (label-new) l)) (do (jump (if when 4 5) l) (jump 10 unlike) (compare op (row-a r) (row-b r) i)))   ; or they can't be ordered
    (let (at (sum-of c i) s (its-row at) n (if (and (>= at 0) (fixed (row-b s))) (constant-of (row-b s)) 0)
          high (and n (= (row-op s) 34) (is-kept (<< -1 n))) bits (and n (= (row-op s) 30) (word-4 n)) x (if (or high bits) (row-a s) c))
      (jump (if when 5 4) l)
      (let (p (find-place x RAX -1 0 0))
        (if bits (do (rex 1 0 p) (b 0xf7) (pair 0 p) (b4 n) (put-text)) (rr 0x85 p (if high KEEPS-CONSTANT p)))
        (ready x p RAX)))))

;; OPERATIONS
(def (swaps op) (or (= op 24) (= op 26) (u< (- op 30) 3)))
(def (whole-code op) (case op 24 0x03 25 0x2b 26 0x1af 30 0x23 31 0x0b 32 0x33 0))
(def (number-form op) (case op 24 0 25 5 30 4 31 1 32 6 0))
;; The row that makes r by a shift which an address can do as well, or -1.
(def (times-of r i) (let (at (sum-of r i) s (its-row at)) (if (and (>= at 0) (= (row-op s) 33) (fixed (row-b s)) (u< (constant-of (row-b s)) 4)) at -1)))
(def (print-two op d a b i)
  (if (and (= op 24) (word-float d a b i)) 0
    (and (swaps op) (fixed a) (not (fixed b))) (print-two op d b a i)
    (and (= op 24) (not (fixed b)) (>= (times-of a i) 0) (< (times-of b i) 0)) (print-two op d b a i)
    (tests-again op) (print-test op d a b i)
    (u< (- op 40) 4) (print-floats op d a b i)
    (u< (- op 27) 3) (print-wide op d a b)
    (u< (- op 33) 3) (print-shift op d a b)
    (let (to (goal d RAX) k (if (fixed b) (constant-of b) LOWEST) p (find-place a RAX to 0 0))
      (if (word-4 k)
          (do
            (if (and (= op 24) (!= to p)) (lea to p k)
              (and (= op 25) (!= to p) (word-4 (- 0 k))) (lea to p (- 0 k))
              (= op 26) (do (rex 1 to p) (b 0x69) (pair to p) (b4 k) (put-text))
              (do (ri (number-form op) to k) (copy-place to p)))
            (ready a p RAX))
        (if (and (= op 30) (fixed b) (is-kept (^ k -1))) (do (vrr 2 0 1 0xf2 to KEEPS-CONSTANT p) (ready a p RAX))
        (and (fixed b) (!= p KEEPS-CONSTANT) (not (is-kept k)))
          (do (with-word (whole-code op) to k) (copy-place to p) (ready a p RAX))
        (let (times (if (= op 24) (times-of b i) -1) r (its-row times) b (if (>= times 0) (come-from (row-a r) i) b) q (find-place b RDX -1 (bit to) (bit-of a)))
          (if (>= times 0) (lea-sum to p q (constant-of (row-b r)))
            (and (= op 24) (!= to p) (!= (& p 7) 5)) (lea-sum to p q 0)
            (and (= to q) (!= p q)) (if (swaps op) (rr (whole-code op) to p) (do (copy-place to RAX) (rr (whole-code op) RAX q) (copy-place RAX p)))
            (do (rr (whole-code op) to q) (copy-place to p)))
          (ready b q RDX)
          (ready a p RAX)))))))
;; A float and the word that holds it differ by a constant: it is added where floats lie. to = p + v, both of them there.
(def (add-far to p v)
  (if (is-kept v) (vrr 1 1 0 0xd4 to KEEPS-FLOAT p)
    (is-kept (- 0 v)) (vrr 1 1 0 0xfb to p KEEPS-FLOAT)
    (do (vex 1 1 0 to p 0) (b 0xd4) (b (| 5 (<< (& to 7) 3))) (far TO-WORD v 0) (put-text))))
(def (float-word d a i)
  (let (float (and (= (its-kind d) NUM) (!= (its-kind a) NUM)) at (if float (stepped-from a i) -1) r (its-row at) x (come-from (if (< at 0) a (row-a r)) i)
        from (if float (loaded-for x i) -1) loaded (and (>= from 0) (> (its-op from) 18)))
    (and loaded
      (let (to (goal d FLOATS))
        (if (>= at 0) (add-far to to (constant-of (row-b r))))
        (load-float to from i)
        1))))
(def (word-float d a b i)
  (let (x (if (fixed b) (come-from a i) a))
    (and (= (its-kind x) NUM)
      (let (to (goal d RAX) p (find-place x FLOATS -1 0 0))
        (copy-place to FLOATS) (add-far FLOATS p (constant-of b)) (ready x p FLOATS) 1))))
(def (print-shift op d a b)
  (let (to (goal d RAX) p (find-place a RAX to 0 0))
    (if (fixed b) (do (shift (case op 33 4 34 5 7) to (& (constant-of b) 63)) (copy-place to p))
      (let (q (find-place b RDX -1 (bit to) (bit-of a)))
        (vrr 2 (case op 33 1 34 3 2) 1 0xf7 to q p)
        (ready b q RDX)))
    (ready a p RAX)))
;; / % mulh: over rax and rdx
(def (print-wide op d a b)
  (let (to (goal d RAX) q (if (and (!= op 29) (fixed b)) (pick INT -1 0 0) (find-place b RDX -1 (bit to) 0)) p (find-place a RAX -1 0 (bit q)))
    (copy-place to (if (= op 27) RAX RDX))
    (rex 1 0 q) (b 0xf7) (pair (if (= op 29) 5 7) q) (put-text)
    (if (!= op 29) (do (b 0x48) (b 0x99) (put-text)))
    (if (and (!= op 29) (fixed b)) (load-word q (constant-of b)) (ready b q RDX))
    (copy-place RAX p)
    (ready a p RAX)))
(def (print-test op d a b i)
  (let (to (goal d RAX))
    (if (= op 45) (do (rr 0x23 to RDX) (rr 0x1b6 RDX RDX) (rex 0 0 RDX) (code 0x19b) (pair 0 RDX) (put-text)))
    (rr 0x1b6 to RAX)
    (rex 0 0 RAX) (code (+ 0x190 (& (condition-of op a b) 15))) (pair 0 RAX) (put-text)
    (compare op a b i)))
(def (print-floats op d a b i)
  (let (to (goal d FLOATS) p (float-place a FLOATS to 0 0 i) q (float-place b (+ FLOATS 1) -1 (bit to) (bit-of a) i))
    (vrr 1 3 0 (case op 40 0x58 41 0x5c 42 0x59 0x5e) to p q)
    (float-ready b q (+ FLOATS 1) i)
    (float-ready a p FLOATS i)))
(def (print-one op d a)
  (if (= op 49)
      (let (to (goal d RAX) p (find-place a FLOATS -1 0 0)) (vrr 1 3 1 0x2c to 0 p) (ready a p FLOATS))
    (= op 48)
      (let (to (goal d FLOATS) p (find-place a RAX -1 0 0)) (vrr 1 3 1 0x2a to to p) (zero-place to) (ready a p RAX))
    (let (to (goal d FLOATS) p (find-place a FLOATS -1 0 0))
      (if (= op 44) (vrr 1 3 0 0x51 to p p) (do (vex 3 1 0 to p p) (b 0x0b) (pair to p) (b 9) (put-text)))
      (ready a p FLOATS))))

(def (print-load op d a n i)
  (let (to (goal d (if (and (= (its-kind d) NUM) (= op 19)) FLOATS RAX)))
    (choose-address a n i 0)
    (if (>= to FLOATS) (vmem 0x10 to)
      (do (case op 16 (mem 1 0x1b6 to 0) 17 (mem 1 0x1b7 to 0) 18 (mem 0 0x8b to 0) (mem 1 0x8b to 0)) (put-text)))
    (address-ready)))
(def (print-store op d a n i)
  (let (at (if (= op 23) (stepped-from d i) -1) x (if (= op 23) (come-from (if (>= at 0) (row-a (its-row at)) d) i) d))
    (if (and (= (its-kind x) NUM) (not (fixed x)))
        (let (p (find-place x FLOATS -1 0 0))
          (choose-address a n i 0) (vmem 0x11 (if (>= at 0) FLOATS p)) (address-ready)
          (if (>= at 0) (add-far FLOATS p (constant-of (row-b (its-row at))))) (ready x p FLOATS))
      (store-word op d a n i))))
(def (store-word op d a n i)
  (if (and (fixed d) (word-4 (constant-of d)))
      (let (v (constant-of d))
        (choose-address a n i 0)
        (if (= op 21) (b 0x66))
        (mem (= op 23) (if (= op 20) 0xc6 0xc7) 0 (case op 20 1 21 2 4))
        (case op 20 (b v) 21 (do (b v) (b (>> v 8))) (b4 v))
        (put-text)
        (address-ready))
    (let (float (and (= op 23) (= (its-kind d) NUM) (not (fixed d))) s (if float FLOATS RDX) q (find-place d s -1 0 0))
      ;; The value may need rdx itself, so an index must have a register then: both are words, and only a constant has none.
      (choose-address a n i (bit-of d))
      (if float (vmem 0x11 q)
        (do (if (= op 21) (b 0x66)) (mem (= op 23) (if (= op 20) 0x88 0x89) q 0) (put-text)))
      (address-ready)
      (ready d q s))))

(def (reach from to) (store4 from 0 (- to (+ from 4))))
(def (jump-over from to) (do (store1 from 0 0xe9) (reach (+ from 1) to)))
(def REST-BYTES 5)
(def (rest-here) (do (b 15) (b 31) (b 0x44) (b 0) (b 0) (put-text)))

(def (system-instruction i) (do (b 15) (b 5) (put-text)))

(def (return-instruction) (do (b 0xc3) (put-text)))

(def (restore-values) (rm 1 0x8b R15 RSP -8))

(def (save-values) (rm 1 0x89 R15 RSP -8))

(def (code-space n) (take n))
(def (code-open) (code-align))
(def (code-close) (code-align))
;; Clears 32 bytes at a time, so up to 24 behind the new top too: nothing is there.
(def (clear-frame)
  (do
      ;; rax goes from the old top to the new one:  l: vmovdqu [rax], ymm0; add rax, 32; cmp rax, r15; jb l
      (b 0x72) (b -13) (put-text) (rr 0x3b RAX R15) (ri 0 RAX 32) (b 0xc5) (b 0xfe) (b 0x7f) (b 0) (put-text) (vrr 1 1 0 0xef FLOATS FLOATS FLOATS)))

(def (fixed-update i stop) 0)

(def (print-arm-loop basep idxp stepp stepval limitp valp disp old) 0)
