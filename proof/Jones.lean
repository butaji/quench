import Lean
/-!
Typed Jones optimality, stated once for every front end.

A front end is an interpreter in QC, so what `mix` leaves of a program is a QC term whatever the source
language was. `E` is the part of QC a typed program needs. It has no kind test, no allocation and no call
of the runtime: a residual that keeps one of them is not an `E`, and there is no theorem about it.

`Jones R T` compares a residual `R` with the typed program `T` it was made from: on every input on which
`T` answers, `R` gives the same answer, and its cost is at most the cost of `T` plus the stated slack.
Cost is the count of `qc/qx/work.qc` taken along the run: one for each operation, `if` and call.
-/
namespace Jones

inductive Val
  | int (n : Int)       -- a 64-bit integer
  | bool (b : Bool)
  | ref (l : Nat)       -- a block
  | other (n : Nat)     -- anything else (a float, a text), never looked into
  deriving DecidableEq, Repr

inductive Op
  | add | sub | and | eq | le | lt
  | mul | div | rem | or | xor | shl | shr
  | fadd | fsub | fmul | fdiv | frem | fpow | fsqrt | ffloor | flt | fle | feq | i2f | f2i
  deriving DecidableEq, Repr

/-- `var i` counts the lets around it first, innermost first, then the parameters in order. -/
inductive E
  | var (i : Nat)
  | lit (v : Val)
  | real (text : String)
  | op (o : Op) (as : List E)
  | ite (c a b : E)
  | lete (v b : E)
  | call (f : Nat) (as : List E)
  | load (p : E) (i : Int)
  | store (p : E) (i : Int) (v : E)
  | poll                 -- (gc-point)

abbrev Prog := List E
abbrev Heap := Nat → Int → Val
abbrev Res := Option (Val × Heap × Nat)
abbrev Calls := Nat → List Val → Heap → Res

/-- What the proofs do not look into: every theorem holds for every choice of these. -/
structure Model where
  prim : Op → List Val → Option Val
  real : String → Val

def wrap (n : Int) : Int := Int.bmod n (2 ^ 64)
def band (a b : Int) : Int := (BitVec.ofInt 64 a &&& BitVec.ofInt 64 b).toInt
def bit (p : Prop) [Decidable p] : Val := .int (if p then 1 else 0)
def truthy : Val → Bool
  | .int n => n != 0
  | .bool b => b
  | _ => true

/-- Integer operations stop on anything but integers, as the kernel does. -/
def apply (M : Model) : Op → List Val → Option Val
  | .add, [.int a, .int b] => some (.int (wrap (a + b)))
  | .sub, [.int a, .int b] => some (.int (wrap (a - b)))
  | .and, [.int a, .int b] => some (.int (band a b))
  | .eq, [.int a, .int b] => some (bit (a = b))
  | .le, [.int a, .int b] => some (bit (a ≤ b))
  | .lt, [.int a, .int b] => some (bit (a < b))
  | .add, _ | .sub, _ | .and, _ | .eq, _ | .le, _ | .lt, _ => none
  | o, as => M.prim o as

def Heap.put (h : Heap) (l : Nat) (i : Int) (v : Val) : Heap :=
  fun l' i' => if l' = l ∧ i' = i then v else h l' i'

mutual
/-- A term under what its calls answer: the value, the heap after, the cost. -/
def ev (M : Model) (C : Calls) : E → List Val → Heap → Res
  | .var i, env, h => env[i]?.bind fun v => some (v, h, 0)
  | .lit v, _, h => some (v, h, 0)
  | .real t, _, h => some (M.real t, h, 0)
  | .op o as, env, h =>
    (evs M C as env h).bind fun (vs, h, c) => (apply M o vs).bind fun v => some (v, h, c + 1)
  | .ite t a b, env, h =>
    (ev M C t env h).bind fun (v, h, c) =>
      (if truthy v then ev M C a env h else ev M C b env h).bind fun (r, h, c') => some (r, h, c + c' + 1)
  | .lete v b, env, h =>
    (ev M C v env h).bind fun (x, h, c) => (ev M C b (x :: env) h).bind fun (r, h, c') => some (r, h, c + c')
  | .call f as, env, h =>
    (evs M C as env h).bind fun (vs, h, c) => (C f vs h).bind fun (r, h, c') => some (r, h, c + c' + 1)
  | .load p i, env, h =>
    (ev M C p env h).bind fun (x, h, c) => match x with | .ref l => some (h l i, h, c + 1) | _ => none
  | .store p i v, env, h =>
    (ev M C p env h).bind fun (x, h, c) => (ev M C v env h).bind fun (y, h, c') =>
      match x with | .ref l => some (y, h.put l i y, c + c' + 1) | _ => none
  | .poll, _, h => some (.int 0, h, 1)
def evs (M : Model) (C : Calls) : List E → List Val → Heap → Option (List Val × Heap × Nat)
  | [], _, h => some ([], h, 0)
  | a :: as, env, h =>
    (ev M C a env h).bind fun (v, h, c) => (evs M C as env h).bind fun (vs, h, c') => some (v :: vs, h, c + c')
end

/-- The calls of a program, to depth `n`. -/
def run (M : Model) (P : Prog) : Nat → Calls
  | 0 => fun _ _ _ => none
  | n + 1 => fun f as h => P[f]?.bind fun b => ev M (run M P n) b as h

/-- How a function `f` of the residual stands for a function `g` of the program: on which arguments, and
    where the caller finds the answer. -/
structure Row where
  f : Nat
  g : Nat
  args : Model → List Val → List Val → Prop                      -- arguments of `f`, arguments of `g`
  ans : List Val → Val → Heap → Val → Heap → Prop := fun _ v h w h' => w = v ∧ h' = h
  once : Nat := 0                                                -- what one call from outside may cost more

/-- What the residual may cost beyond the program: `once`, and `per` for each `every` of the program's cost
    (the collector's safepoints). All zero is Jones optimality in the strict sense. -/
structure Slack where
  once : Nat := 0
  per : Nat := 0
  every : Nat := 1
def Slack.over (s : Slack) (c : Nat) : Nat := s.once + s.per * (c / s.every)

/-- Typed Jones optimality of the residual `R` against the typed program `T` it was made from. -/
def Jones (R T : Prog) (row : Row) (s : Slack) : Prop :=
  ∀ (M : Model) (as bs : List Val) (h : Heap) (n : Nat) (v : Val) (h₁ : Heap) (c : Nat),
    row.args M as bs → run M T n row.g bs h = some (v, h₁, c) →
    ∃ m w h₂ c', run M R m row.f as h = some (w, h₂, c') ∧ row.ans as v h₁ w h₂ ∧ c' ≤ c + s.over c

/-! ## More depth never changes an answer -/

def Below (C D : Calls) : Prop := ∀ f as h r, C f as h = some r → D f as h = some r

mutual
theorem ev_mono {M C D} (cd : Below C D) : ∀ e env h r, ev M C e env h = some r → ev M D e env h = some r
  | .var _, _, _, _, hr => by simpa [ev] using hr
  | .lit _, _, _, _, hr => by simpa [ev] using hr
  | .real _, _, _, _, hr => by simpa [ev] using hr
  | .poll, _, _, _, hr => by simpa [ev] using hr
  | .op o as, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, hr⟩ := hr; exact ⟨x, evs_mono cd _ _ _ _ hx, hr⟩
  | .ite t a b, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, y, hy, hr⟩ := hr
    refine ⟨x, ev_mono cd _ _ _ _ hx, y, ?_, hr⟩
    split at hy
    · rename_i ht; rw [ite_eq_left ht]; exact ev_mono cd _ _ _ _ hy
    · rename_i ht; rw [ite_eq_right ht]; exact ev_mono cd _ _ _ _ hy
  | .lete v b, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, y, hy, hr⟩ := hr
    exact ⟨x, ev_mono cd _ _ _ _ hx, y, ev_mono cd _ _ _ _ hy, hr⟩
  | .call f as, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, y, hy, hr⟩ := hr
    exact ⟨x, evs_mono cd _ _ _ _ hx, y, cd _ _ _ _ hy, hr⟩
  | .load p i, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, hr⟩ := hr; exact ⟨x, ev_mono cd _ _ _ _ hx, hr⟩
  | .store p i v, env, h, r, hr => by
    simp only [ev, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, y, hy, hr⟩ := hr
    exact ⟨x, ev_mono cd _ _ _ _ hx, y, ev_mono cd _ _ _ _ hy, hr⟩
theorem evs_mono {M C D} (cd : Below C D) : ∀ es env h r, evs M C es env h = some r → evs M D es env h = some r
  | [], _, _, _, hr => by simpa [evs] using hr
  | a :: as, env, h, r, hr => by
    simp only [evs, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨x, hx, y, hy, hr⟩ := hr
    exact ⟨x, ev_mono cd _ _ _ _ hx, y, evs_mono cd _ _ _ _ hy, hr⟩
end

theorem run_step {M P} : ∀ n, Below (run M P n) (run M P (n + 1))
  | 0 => fun _ _ _ _ h => by simp [run] at h
  | n + 1 => fun f as h r hr => by
    simp only [run, Option.bind_eq_some_iff] at hr ⊢
    obtain ⟨b, hb, hr⟩ := hr; exact ⟨b, hb, ev_mono (run_step n) _ _ _ _ hr⟩

theorem run_le {M P n m} (h : n ≤ m) : Below (run M P n) (run M P m) := by
  induction h with
  | refl => exact fun _ _ _ _ h => h
  | step _ ih => exact fun f as h r hr => run_step _ _ _ _ _ (ih f as h r hr)

/-! ## Rule 1: two programs in step -/

def Meets (M : Model) (rows : List Row) (CR CT : Calls) : Prop :=
  ∀ row ∈ rows, ∀ as bs h v h₁ c, row.args M as bs → CT row.g bs h = some (v, h₁, c) →
    ∃ w h₂ c', CR row.f as h = some (w, h₂, c') ∧ row.ans as v h₁ w h₂ ∧ c' ≤ c + row.once

/-- A call that answers answers the same when its body is put in its place. -/
def Opens (M : Model) (T : Prog) (CT : Calls) : Prop :=
  ∀ g bs h r, CT g bs h = some r → (T[g]?.bind fun b => ev M CT b bs h) = some r

/-- When each body meets its row under calls that meet theirs, the programs meet at every depth. The program's
    calls may be opened on the way: that is how a helper the residual has no call of, and the last pass of a
    loop that tests at its other end, are answered. -/
theorem in_step {R T} (rows : List Row)
    (step : ∀ M CR CT, Opens M T CT → Meets M rows CR CT →
      Meets M rows (fun f as h => R[f]?.bind fun b => ev M CR b as h) (fun f as h => T[f]?.bind fun b => ev M CT b as h)) :
    ∀ row ∈ rows, Jones R T row { once := row.once } := by
  have all (M) : ∀ n, Meets M rows (run M R n) (run M T n) := by
    intro n
    induction n with
    | zero => exact fun _ _ _ _ _ _ _ _ _ h => by simp [run] at h
    | succ n ih => exact step M _ _ (fun g bs h r hr => run_step n g bs h r hr) ih
  intro row hr M as bs h n v h₁ c ha ht
  obtain ⟨w, h₂, c', hw, hans, hc⟩ := all M n row hr as bs h v h₁ c ha ht
  exact ⟨n, w, h₂, c', hw, hans, by simp [Slack.over]; omega⟩

/-! ## Rule 2: a counted loop with a safepoint after each strip of 4096 passes -/

theorem wrap_id {n : Int} (h : -2 ^ 62 ≤ n) (h' : n ≤ 2 ^ 62) : wrap n = n := by
  unfold wrap; rw [Int.bmod_def]; omega

theorem next_id {lo i hi : Int} (l : lo ≤ i) (h : i ≤ hi) (a : 0 ≤ lo) (b : hi ≤ 2 ^ 61) : wrap (i + 1) = i + 1 :=
  wrap_id (by omega) (by omega)

theorem last_or_not {i hi : Int} (_ : i ≤ hi) : i ≠ hi ∨ i = hi := by omega

theorem last_piece {n : Int} (h : 0 ≤ n) (h' : n ≤ 2 ^ 62) :
    band n (-4096) = 0 ↔ n < 4096 := by
  unfold band
  obtain ⟨m, rfl⟩ := Int.eq_ofNat_of_zero_le h
  have hm : m < 2 ^ 64 := by omega
  have key : (BitVec.ofInt 64 (m : Int) &&& BitVec.ofInt 64 (-4096)) = BitVec.ofNat 64 (m / 4096 * 4096) := by
    apply BitVec.eq_of_getLsbD_eq
    intro i hi
    have e : BitVec.ofInt 64 (-4096) = ~~~ BitVec.ofNat 64 (2 ^ 12 - 1) := by decide
    have p : m / 4096 * 4096 = (m >>> 12) <<< 12 := by simp [Nat.shiftRight_eq_div_pow, Nat.shiftLeft_eq]
    rw [e, p]
    simp only [BitVec.getLsbD_and, BitVec.getLsbD_not, BitVec.getLsbD_ofNat, BitVec.ofInt_natCast,
      Nat.testBit_shiftLeft, Nat.testBit_shiftRight, Nat.testBit_two_pow_sub_one, hi, decide_true, Bool.true_and]
    by_cases q : i < 12
    · simp [q, Nat.not_le.mpr q]
    · have : 12 + (i - 12) = i := by omega
      simp [q, Nat.not_lt.mp q, this]
  rw [key, ← BitVec.toInt_zero (w := 64), BitVec.toInt_inj, ← BitVec.toNat_inj]
  simp only [BitVec.toNat_ofNat]
  omega

/-- What rule 2 asks. The program's loop is `w`, on `at_ i s` in pass `i` with `s` carried in; the residual's is
    `f`, on `arg i e s` where `e` is the last pass before the next safepoint. A pass of the residual costs what
    the program's costs; the pass that ends a strip costs up to 8 more, and the last pass nothing more. -/
structure Counted {σ : Type} (M : Model) (R T : Prog) (f w : Nat) (lo n : Int)
    (at_ : Int → σ → List Val) (arg : Int → Int → σ → List Val) (ans : σ → Val) : Prop where
  low : 0 ≤ lo
  high : n ≤ 2 ^ 61
  pass : ∀ CT i s h r, lo ≤ i → i ≤ n → (T[w]?.bind fun t => ev M CT t (at_ i s) h) = some r →
    ∃ s' v h' c c', CT w (at_ (i + 1) s') h = some (v, h', c) ∧ r = (v, h', c') ∧ c + 4 ≤ c' ∧
      ∀ CR e, i ≤ e → e ≤ n →
        (i ≠ e → ∀ x hx cx, CR f (arg (i + 1) e s') h = some (x, hx, cx) →
          (R[f]?.bind fun t => ev M CR t (arg i e s) h) = some (x, hx, cx + (c' - c))) ∧
        (i = e → e ≠ n → ∀ x hx cx, CR f (arg (i + 1) (if n - (i + 1) < 4096 then n else i + 1 + 4095) s') h = some (x, hx, cx) →
          ∃ k, k ≤ 8 ∧ (R[f]?.bind fun t => ev M CR t (arg i e s) h) = some (x, hx, cx + (c' - c) + k)) ∧
        (i = e → e = n → (R[f]?.bind fun t => ev M CR t (arg i e s) h) = some (ans s', h, c' - c))
  stop : ∀ CT s h r, (T[w]?.bind fun t => ev M CT t (at_ (n + 1) s) h) = some r → ∃ c, r = (ans s, h, c)

/-- The arguments of a loop entered at any pass from `lo` to `n`, with the strip that starts there. -/
def loopArgs {σ : Type} (lo n : Int) (at_ : Int → σ → List Val) (arg : Int → Int → σ → List Val) (as bs : List Val) : Prop :=
  ∃ i e s, lo ≤ i ∧ i ≤ e ∧ e ≤ n ∧ (e = n ∨ e = i + 4095) ∧ as = arg i e s ∧ bs = at_ i s

theorem counted {σ : Type} {R T : Prog} {f w : Nat} {lo n : Int}
    {at_ : Int → σ → List Val} {arg : Int → Int → σ → List Val} {ans : σ → Val}
    (k : ∀ M, Counted M R T f w lo n at_ arg ans) :
    Jones R T { f, g := w, args := fun _ => loopArgs lo n at_ arg } { per := 8, every := 16384 } := by
  have all (M : Model) : ∀ (m : Nat) (i e : Int) (s : σ) (h : Heap) v h' c, lo ≤ i → i ≤ e → e ≤ n →
      run M T m w (at_ i s) h = some (v, h', c) →
      h' = h ∧ 4 * (n - i + 1) ≤ c ∧ ∃ N c', run M R N f (arg i e s) h = some (v, h, c') ∧ (c' : Int) ≤ c + 8 * ((n - e + 4095) / 4096) := by
    intro m
    induction m with
    | zero => intro i e s h v h' c _ _ _ hr; simp [run] at hr
    | succ m ih =>
      intro i e s h v h' c hi he hn hr
      obtain ⟨s', v', h₂, c₂, c₃, hc, hv, hle, hR⟩ := (k M).pass _ i s h _ hi (by omega) hr
      cases hv
      by_cases q : i = e
      · by_cases z : e = n
        · -- the last pass: the program goes round once more, only to stop
          cases m with
          | zero => simp [run] at hc
          | succ m =>
            have hin : i = n := by omega
            rw [hin] at hc
            obtain ⟨cx, hx⟩ := (k M).stop _ _ _ _ hc
            cases hx
            exact ⟨rfl, by omega, 1, _, (hR (run M R 0) e he hn).2.2 q z, by omega⟩
        · obtain ⟨hh, hlow, N, c', hN, hc'⟩ := ih (i + 1) (if n - (i + 1) < 4096 then n else i + 1 + 4095) s' h _ _ _
            (by omega) (by split <;> omega) (by split <;> omega) hc
          subst hh
          obtain ⟨j, hj, hrun⟩ := (hR (run M R N) e he hn).2.1 q z _ _ _ hN
          refine ⟨rfl, by omega, N + 1, c' + (c - c₂) + j, hrun, ?_⟩
          split at hc' <;> omega
      · obtain ⟨hh, hlow, N, c', hN, hc'⟩ := ih (i + 1) e s' h _ _ _ (by omega) (by omega) hn hc
        subst hh
        exact ⟨rfl, by omega, N + 1, c' + (c - c₂), (hR (run M R N) e he hn).1 q _ _ _ hN, by omega⟩
  rintro M as bs h m v h₁ c ⟨i, e, s, hi, he, hn, hs, rfl, rfl⟩ hr
  obtain ⟨hh, hlow, N, c', hR, hc⟩ := all M m i e s h v h₁ c hi he hn hr
  exact ⟨N, v, h, c', hR, ⟨rfl, hh.symm⟩, by simp [Slack.over]; omega⟩

/-! ## The tactics: one for each rule, the same for every front end -/

theorem add_int {M a b} : apply M .add [.int a, .int b] = some (.int (wrap (a + b))) := rfl
theorem le_int {M a b} : apply M .le [.int a, .int b] = some (bit (a ≤ b)) := rfl
theorem lt_int {M a b} : apply M .lt [.int a, .int b] = some (bit (a < b)) := rfl
theorem eq_int {M a b} : apply M .eq [.int a, .int b] = some (bit (a = b)) := rfl
theorem truthy_bit {p : Prop} [Decidable p] : truthy (bit p) = decide p := by by_cases h : p <;> simp [bit, truthy, h]

section
open Lean Elab Tactic Meta

/-- What a run waits for: an operation, a test or a call with nothing left to run inside it. -/
def waiting (ty : Expr) (want : Expr → Bool) : Option Expr :=
  let waits (e : Expr) := e.isAppOfArity ``apply 3 || e.isAppOfArity ``truthy 1 || (e.getAppFn.isFVar && e.getAppNumArgs == 3)
  ty.find? fun e => !e.hasLooseBVars && waits e && want e && e.getAppArgs.all fun a => (a.find? waits).isNone

syntax "open_body " ident ident : tactic
macro_rules | `(tactic| open_body $h $T:ident) => `(tactic| simp only [$T:ident, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some] at $h:ident)

/-- What the context says of integers, as terms for `simp`. -/
def bounds : TacticM (Array Term) := withMainContext do
  (← getLCtx).foldlM (init := #[]) fun found d => do
    if d.isImplementationDetail then return found
    let ty ← instantiateMVars d.type
    if (ty.isAppOfArity ``LE.le 4 || ty.isAppOfArity ``Eq 3 || ty.isAppOfArity ``Ne 3) && ty.getArg! 0 == mkConst ``Int then return found.push (← Term.exprToSyntax d.toExpr) else return found

/-- Runs the program's side to its end, one goal for each way it can go. A call of a function in the list, one
    the residual has no call of, is opened where it stands. -/
syntax "run_opaque " ident : tactic
elab_rules : tactic | `(tactic| run_opaque $h) => do
  evalTactic (← `(tactic| try simp only [ev, evs, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some, Option.bind_none,
    ite_true, ite_false, reduceIte, Bool.false_eq_true, reduceCtorEq, Nat.zero_add, Nat.add_zero] at $h:ident))
  unless (← getUnsolvedGoals).isEmpty do withMainContext do
    if let some e := waiting (← instantiateMVars (← getLocalDeclFromUserName h.getId).type) fun _ => true then
      let t ← Term.exprToSyntax e
      if e.getAppFn.isFVar then evalTactic (← `(tactic| (rcases hq : $t with _ | ⟨_, _, _⟩ <;> simp only [hq] at $h:ident <;> run_opaque $h)))
      else evalTactic (← `(tactic| (cases hq : $t <;> simp only [hq] at $h:ident <;> run_opaque $h)))
syntax "run_program " ident ident ident "[" num,* "]" : tactic
elab_rules : tactic | `(tactic| run_program $h $opens $T [$helpers,*]) => do
  let known := #[← `(Int.le_refl)] ++ (← bounds)
  evalTactic (← `(tactic| try simp only [ev, evs, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some, Option.bind_none,
    ite_true, ite_false, reduceIte, Bool.false_eq_true, reduceCtorEq, Nat.zero_add, Nat.add_zero, add_int, le_int, lt_int, eq_int, truthy_bit,
    decide_true, decide_false, decide_eq_true_eq, $[$known:term],*] at $h:ident))
  unless (← getUnsolvedGoals).isEmpty do withMainContext do
    let ty ← instantiateMVars (← getLocalDeclFromUserName h.getId).type
    if let some e := waiting ty fun _ => true then
      let t ← Term.exprToSyntax e
      let helper := e.getAppFn.isFVar && helpers.getElems.any fun k => (e.getArg! 0).nat? == some k.getNat
      if helper then
        evalTactic (← `(tactic| (rcases hq : $t with _ | ⟨_, _, _⟩ <;> simp only [hq, Option.bind_some, Option.bind_none, reduceCtorEq] at $h:ident)))
        unless (← getUnsolvedGoals).isEmpty do
          evalTactic (← `(tactic| (have hu := $opens _ _ _ _ hq; clear hq; open_body hu $T; run_program hu $opens $T [$helpers,*])))
          evalTactic (← `(tactic| all_goals (cases hu; run_program $h $opens $T [$helpers,*])))
      else if e.getAppFn.isFVar then evalTactic (← `(tactic| (rcases hq : $t with _ | ⟨_, _, _⟩ <;> simp only [hq] at $h:ident <;> run_program $h $opens $T [$helpers,*])))
      else evalTactic (← `(tactic| (cases hq : $t <;> simp only [hq] at $h:ident <;> run_program $h $opens $T [$helpers,*])))

/-- The arguments of a call fit a row. -/
macro "row_args" : tactic => do
  let hole ← `(term| _)
  let plain ← (Array.range 9).mapM fun n => do `(tactic| exact ⟨$(Array.replicate n hole),*, rfl, rfl⟩)
  let bounded ← (Array.range 9).mapM fun n => do `(tactic| exact ⟨$(Array.replicate (n + 1) hole),*, ⟨by omega, by omega⟩, rfl, rfl⟩)
  let all := plain ++ bounded
  `(tactic| first $[| $all:tactic]*)

/-- Runs the residual's side with what the program's run found out, answering its calls by the rows. -/
syntax "run_residual" : tactic
elab_rules : tactic | `(tactic| run_residual) => do
  let found ← withMainContext do
    (← getLCtx).foldlM (init := #[]) fun (found : Array Term) d => do
      if d.isImplementationDetail || !(← instantiateMVars d.type).isEq then return found else return found.push (← Term.exprToSyntax d.toExpr)
  let found := (← bounds) ++ found
  evalTactic (← `(tactic| try simp only [ev, evs, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some,
    Option.bind_none, ite_true, ite_false, reduceIte, Bool.false_eq_true, reduceCtorEq, Nat.zero_add, Nat.add_zero, add_int, le_int, lt_int, eq_int,
    truthy_bit, decide_true, decide_false, decide_eq_true_eq, $[$found:term],*]))
  unless (← getUnsolvedGoals).isEmpty do withMainContext do
    if let some e := waiting (← instantiateMVars (← getMainTarget)) (·.getAppFn.isFVar) then
      let as ← Term.exprToSyntax (e.getArg! 1)
      for d in ← getLCtx do
        if d.isImplementationDetail || !d.type.isForall || (d.type.find? (· == e.appFn!.appFn!)).isNone then continue
        -- only a row of a function the program has called here
        let callOf (ty : Expr) := ty.find? fun c => c.getAppFn.isFVar && c.getAppNumArgs == 3 && c.getAppFn != e.getAppFn
        let some theirs := callOf d.type | continue
        unless (← getLCtx).any fun d' => !d'.type.isForall && (callOf d'.type).any (·.appFn!.appFn! == theirs.appFn!.appFn!) do continue
        let row ← Term.exprToSyntax d.toExpr
        let saved ← saveState
        try
          withoutRecover do
            evalTactic (← `(tactic| obtain ⟨_, _, _, hr, hans, _⟩ := $row $as _ _ _ _ _ (by row_args) (by assumption)))
            evalTactic (← `(tactic| first | (obtain ⟨ha, hb⟩ := hans; subst ha hb) | (obtain ⟨_, ha, hb⟩ := hans; cases ha; subst hb)))
            evalTactic (← `(tactic| run_residual))
          return
        catch _ => saved.restore
      throwError "no row answers {e}"

/-- Ends a way the program can go: the residual goes the same way. Where it has ended before the program has,
    the program's last call is opened, as often as `n` says. -/
syntax "in_answer " num ident ident "[" num,* "]" : tactic
elab_rules : tactic | `(tactic| in_answer $n $opens $T [$helpers,*]) => do
  let saved ← saveState
  try
    withoutRecover do evalTactic (← `(tactic| (run_residual; refine ⟨_, _, _, rfl, ?_, by omega⟩; first | exact ⟨rfl, rfl⟩ | exact ⟨_, rfl, rfl⟩)))
  catch failed =>
    if n.getNat == 0 then throw failed
    saved.restore
    let calls ← withMainContext do (← getLCtx).foldlM (init := #[]) fun (found : Array Term) d => do
      if d.isImplementationDetail then return found
      let some (_, l, _) := (← instantiateMVars d.type).eq? | return found
      if l.getAppFn.isFVar && l.getAppNumArgs == 3 then return found.push (← Term.exprToSyntax d.toExpr) else return found
    let some last := calls.back? | throw failed
    let less := Syntax.mkNumLit (toString (n.getNat - 1))
    evalTactic (← `(tactic| (have hu := $opens _ _ _ _ $last; open_body hu $T; run_program hu $opens $T [$helpers,*])))
    evalTactic (← `(tactic| all_goals (cases hu; in_answer $less $opens $T [$helpers,*])))

end

/-- Rule 1. Every body runs once, with calls that meet their rows; a row that counts from `lo` to `hi` runs
    once for its last pass and once for the others. The list names the program's functions with no row. -/
macro "by_steps" rows:ident R:ident T:ident "[" helpers:num,* "]" : tactic => `(tactic| (
  refine in_step $rows ?_ _ (by simp [$rows:ident])
  intro M CR CT opens ih
  simp only [Meets, $rows:ident, List.mem_cons, List.not_mem_nil, or_false, forall_eq_or_imp, forall_eq] at ih ⊢
  repeat (obtain ⟨_, ih⟩ : _ ∧ _ := ih)
  repeat' apply And.intro
  all_goals
    intro as bs h v h₁ c ha ht
    repeat (obtain ⟨_, ha⟩ : ∃ _, _ := ha)
    first
      | (obtain ⟨⟨lo, hi⟩, ha, hb⟩ : ((_ : Int) ≤ _ ∧ (_ : Int) ≤ _) ∧ _ ∧ _ := ha
         subst ha hb
         have up := next_id lo hi (by decide) (by decide)
         rcases last_or_not hi with ne | last)
      | (obtain ⟨ha, hb⟩ := ha; subst ha hb)
  all_goals
    try subst last
    simp only [$R:ident, $T:ident, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some] at ht ⊢
    run_program ht opens $T [$helpers,*]
    all_goals (cases ht; in_answer 2 opens $T [$helpers,*])))

/-- Rule 2. `at_` is how the program's loop is called in pass `i`, `arg` how the residual's is, `ans` what both
    answer, `next` the shape of what a pass carries on, `lo` and `n` the first and the last pass. -/
macro "by_counting" R:ident T:ident at_:ident arg:ident ans:ident lo:term:max n:term:max next:term:max : tactic => `(tactic| (
  refine counted (ans := $ans) fun M => ⟨by decide, by decide, ?_, ?_⟩
  · intro CT i s h r hi hn ht
    simp only [$T:ident, $at_:ident, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some] at ht
    run_opaque ht
    all_goals first
      | (exfalso; have := @wrap_id; grind [apply, bit, truthy])
      | (cases ht
         have w1 : wrap (i + 1) = i + 1 := wrap_id (by omega) (by omega)
         have up : ∀ v, apply M .add [.int i, .int 1] = some v → v = .int (i + 1) := by
           intro v hv; simp only [apply, w1, Option.some.injEq] at hv; exact hv.symm
         have shifted : ∀ k v, apply M .add [.int (i + k), .int 1] = some v → 0 ≤ k + $lo → k ≤ 4096 → v = .int (i + 1 + k) := by
           intro k v hv _ _
           have w : wrap (i + k + 1) = i + 1 + k := by rw [wrap_id (by omega) (by omega)]; omega
           simp only [apply, w, Option.some.injEq] at hv; exact hv.symm
         first
           | (have := up _ (by assumption); subst this)
           | (have := shifted _ _ (by assumption) (by decide) (by decide); subst this)
         refine ⟨$next, ?_, ?_, ?_, ?_, ?called, ?same, ?cost, ?left⟩
         case called => simp only [$at_:ident]; assumption
         case same => rfl
         case cost => omega
         case left =>
           intro CR e he hen
           refine ⟨fun ne x hx cx hc => ?_, fun eq ne x hx cx hc => ?_, fun eq en => ?_⟩
           · simp only [$arg:ident, $R:ident, List.getElem?_cons_zero, Option.bind_some] at hc ⊢
             run_residual
             simp [apply, bit, truthy, ne, w1, hc]
             try omega
           · subst eq
             simp only [$arg:ident, $R:ident, List.getElem?_cons_zero, Option.bind_some] at hc ⊢
             have w2 : wrap ($n - (i + 1)) = $n - (i + 1) := wrap_id (by omega) (by omega)
             have w3 : wrap (i + 1 + 4095) = i + 1 + 4095 := wrap_id (by omega) (by omega)
             have w4 := last_piece (n := $n - (i + 1)) (by omega) (by omega)
             run_residual
             by_cases q : $n - (i + 1) < 4096
             · rw [ite_eq_left q] at hc
               exact ⟨7, by omega, by simp [apply, bit, truthy, ne, w1, w2, w4.mpr q, hc]; try omega⟩
             · rw [ite_eq_right q] at hc
               exact ⟨8, by omega, by simp [apply, bit, truthy, ne, w1, w2, w3, mt w4.mp q, hc]; try omega⟩
           · subst eq en
             simp only [$arg:ident, $ans:ident, $R:ident, List.getElem?_cons_zero, Option.bind_some]
             run_residual
             simp [apply, bit, truthy]
             try omega)
  · intro CT s h r ht
    simp only [$T:ident, $at_:ident, List.getElem?_cons_zero, List.getElem?_cons_succ, Option.bind_some] at ht
    simp [ev, evs, apply, bit, truthy] at ht
    first | exact ⟨_, ht.symm⟩ | (simp only [$ans:ident]; exact ⟨_, ht.symm⟩)))

end Jones
