# Quiet rare-function placement trial

`visit-seldom` retains every `CLOSED` rare function behind other rare
functions. That also retains `OWN-ONLY` functions, although a no-write helper
can be needed by the runtime. The trial narrows that retention to
`CLOSED && !OWN-ONLY`, leaving explicit apart functions in the existing queue
and visiting no-write helpers with their callers.

A 39b2b6f918 private trial reported 117/118 goals kept for the control and
118/118 for the placement candidate. Those figures are not a valid comparison:
inspection showed the candidate was built with the rejected JavaScript
float-form guard, while the control was built without it. This trial is
therefore uncredited. The guard has been removed; both changes are now being
verified together from a fresh QX build on the merged source.
