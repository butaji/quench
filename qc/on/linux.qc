;; What was measured on Linux. The rules are the same for all and ask for these names; every system's file has all of them.
(def PAGE 4096)
(def FIRST-MEMORY (<< 1 20))   ; of a WebAssembly module: an instruction holds an address as low as this
(def VALUES-BYTES (<< 1 30))   ; the stack of values
(def WINDOW (<< 1 17))     ; how much a program that collects often allocates at least between two collections
(def HEADROOM (<< 1 19))   ; what may be allocated beyond the live set before the next collection
(def FILLING 4)            ; while nothing dies, so many halves of the live set more are allocated before the next collection
(def GROWTH-DISCOUNT 0)
(def LIVE-AHEAD 0)         ; and for a small one the live set times 2 to this
(def MAP-FIXED-ANON 0x32)     ; MAP_PRIVATE | MAP_FIXED | MAP_ANONYMOUS
(def (kept-window made) (min (& (+ made (>> PAGE 1)) (- 0 PAGE)) (>> WINDOW 1)))   ; a window gets smaller again with what is alive: it stays in the cache
;; New memory may come in pieces of 16 KB and more. A small run touches a few words in many places, so it asks for single pages.
(def (small-pieces on) (sys 157 41 on 0 0 0))
(def AROUND (<< 1 16))     ; so much around a page of a file comes with it: a program that is no longer is there as soon as it begins
;; Who watches pages for writing gets each alone, without those around it in the file: one that is watched by nobody asks for three calls instead of one for every second
;; page (userfaultfd with UFFD_USER_MODE_ONLY | O_CLOEXEC; UFFDIO_API with WP_ASYNC; UFFDIO_REGISTER for writes). 1: done. Older systems and some sandboxes refuse.
(def (pages-alone from end)
  (let (fd (sys 323 0x80001 0 0) at (fresh 32))
    (if (< fd 0) 0
      (do (store8 at 0 0xaa) (store8 at 8 (<< 1 15)) (store8 at 16 0) (!= (sys 16 fd 0xc018aa3f at) 0)) (do (sys 3 fd) 0)
      (do (store8 at 0 (int from)) (store8 at 8 (- (int end) (int from))) (store8 at 16 2) (!= (sys 16 fd 0xc020aa00 at) 0)) (do (sys 3 fd) 0)
      1)))
