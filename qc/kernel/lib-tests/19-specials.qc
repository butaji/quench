; => (inf nan -inf -0.00 0 0.000e+00 0 1e-05 1e+01 0)
(list (fmt-f FINF 2) (fmt-e (%fdiv 0.0 0.0) 2 0) (fmt-g (fneg FINF) 6 1) (fmt-f (fneg 0.0) 2) (fmt-g 0.0 6 0) (fmt-e 0.0 3 0) (fmt-f 0.0 0) (fmt-g 1e-5 6 0) (fmt-e 9.5 0 0) (fmt-f 0.5 0))
