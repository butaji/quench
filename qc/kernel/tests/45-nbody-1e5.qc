; => 862574
(let ((step (fn (i x v)
              (if (%lt i 100000)
                  (let ((a (%fsub 0.0 x))
                        (v2 (%fadd v (%fmul a 0.001))))
                    (step (%add i 1) (%fadd x (%fmul v2 0.001)) v2))
                  (%f2i (%fmul x 1000000.0))))))
  (step 0 1.0 0.0))
