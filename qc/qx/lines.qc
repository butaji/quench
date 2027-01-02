;; WHERE THINGS LIE IN THE FILE of a program for x86-64, whose memory lies in it as at its addresses: the table, and lines of 16 bytes.
(use "qx/shared.qc")
(def HOLED 1)
;; The table without its empty pages. Two pages whose functions lie at different places share one page of the file: nobody asks for the others.
(def (every-word p q f) (rec go (i 0) (or (= i PAGE) (and (call f (+ p i) (+ q i)) (go (+ i 8))))))
(def (may-share p q) (or (= (load8 p 0) 0) (= (load8 q 0) 0) (= (load8 p 0) (load8 q 0))))
(def (zero-word p q) (= (load8 p 0) 0))
(def (put-in p q) (do (if (load8 p 0) (store8 q 0 (load8 p 0))) 1))
(room PAGE-PLACE 4096)      ; for each page of the table: where in the file it lies, behind LIES
(def (table-segments records size lies shared)
  (rec go (i 0 n 0)
    (if (= i size) n
      (let (p (+ records i) at (rec fit (k 0) (if (or (= k n) (and (load8 RULES 0) (every-word p (+ shared k) may-share))) k (fit (+ k PAGE)))) end (+ i PAGE))
        (if (and (< end size) (every-word p p zero-word)) (go end n)
          (do (if (= at n) (clear-bytes (+ shared at) PAGE)) (every-word p (+ shared at) put-in)
              (store4 (+ PAGE-PLACE (>> i 10)) 0 at)
              (if (= i 0) (lies-in-file (+ lies at) SMALL-ROOMS (table) SMALL-END 6)   ; rooms follow the first two
                (lies-in-file (+ lies at) PAGE (+ (table) i) (if (= end size) (- TABLE i) PAGE) 6))
              (go end (max n (+ at PAGE)))))))))
(def (record-in shared n) (let (i (* FN n)) (+ shared (load4 (+ PAGE-PLACE (>> (& i (- 0 PAGE)) 10)) 0) (& i (- PAGE 1)))))
(use "qx/reach.qc")
;; The file's memory in lines of 16 bytes. The free ones of the head and of the table are filled first.
(def LINE-COUNT (/ MOST-CODE 16))
(room FREE-LINES LINE-COUNT)
(room FREE-FROM 8)         ; all from here on is free
(room FREE-START 8)        ; the first line that is looked at
;; Only closed images reuse their table holes. For open images index
;; from the first allocatable address, excluding the application rooms.
(room LINE-ORIGIN 8)
(def (start-lines origin from)
  (store8 LINE-ORIGIN 0 origin) (store8 FREE-FROM 0 from) (store8 FREE-START 0 FREE-LINES))
(def (free-line at)
  (let (n (>> (- at (load8 LINE-ORIGIN 0)) 4))
    (if (u< LINE-COUNT n) (wrong "too many image lines"))
    (+ FREE-LINES n)))
(def (line-place p) (+ (load8 LINE-ORIGIN 0) (<< (- p FREE-LINES) 4)))
(def (room-in-file bytes bad)
  (let (n (>> (+ bytes 15) 4) free (load8 FREE-FROM 0) end (free-line free))
    (rec go (p (load8 FREE-START 0) k 0)
      (if (= k n) (do (clear-bytes (- p n) n) (line-place (- p n)))
        (>= p end) (let (at (whole-loops bad free)) (do (rec skip (q p) (if (< q (free-line at)) (do (store1 q 0 1) (skip (+ q 1))))) (store8 FREE-FROM 0 (+ at (<< n 4))) at))
        (go (+ p 1) (if (and (load1 p 0) (or k (not (splits? bad (line-place p))))) (+ k 1) 0))))))
(rare (holes-left) (store8 FREE-START 0 (free-line (load8 FREE-FROM 0))))
;; What is laid out by how often it runs fills no hole further back than a page: each would bring that page for a few instructions.
(def (holes-near) (store8 FREE-START 0 (max (load8 FREE-START 0) (free-line (max (load8 LINE-ORIGIN 0) (- (load8 FREE-FROM 0) PAGE))))))
(def (other-segment) (let (at (+ (pages (load8 FREE-FROM 0)) PAGE)) (do (store8 FREE-FROM 0 at) (holes-left) at)))
;; What a closed program's records say, the free lines of the head and of its table, and where its texts and objects go.
;; The second record says what the system may have back (rt/heap.qc): it has a name as well, so that no function shares its place in the file.
(def (records-named records)
  (do (image-header records) (store8 (+ records FN) 24 1) (rec go (n FIRST-OWN) (if (< n (made)) (do (if (entry-needed n) (let (f (+ records (* FN n))) (do (store8 f 24 n) (store2 f FN-ARITY (fn-params (fn n))) (store4 f 40 (fn-notes (fn n)))))) (go (+ n 1)))))))
(def (lines-freed shared head-bytes table-bytes)
  (rec go (i (>> (+ head-bytes 15) 4)) (if (< (<< i 4) (+ PAGE table-bytes)) (do (let (f (+ shared (- (& (<< i 4) (- 0 FN)) PAGE))) (store1 (+ FREE-LINES i) 0 (or (< (<< i 4) PAGE) (= (| (load8 f 0) (load8 f 24)) 0)))) (go (+ i 1))))))
(def (all-placed shared memory gap after start end)
  (do (store8 shared 48 (place-items start end object-bytes)) (store8 shared 56 (moved-to start)) (place-items memory (texts-end gap) text-bytes) (place-items after start object-bytes)))
(def (codes-told shared)
  (do (rec go (n FIRST-OWN) (if (< n (made)) (do (if (used? n) (store8 (record-in shared n) 24 (lies-at n))) (go (+ n 1))))) (if (opens?) (holes-filled shared))))
