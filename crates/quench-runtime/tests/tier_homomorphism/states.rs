// ---------------------------------------------------------------------------------------------
// Operand states: edge values, then seeded random ones.
// ---------------------------------------------------------------------------------------------

/// Seeded splitmix64: no dependency, same states on every run for a given seed.
pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }
}

const INT_EDGES: [i32; 18] = [
    0,
    1,
    -1,
    2,
    -2,
    3,
    -3,
    7,
    -7,
    46_341,
    -46_341,
    1 << 15,
    -(1 << 15),
    1 << 30,
    -(1 << 30),
    i32::MAX,
    i32::MIN,
    i32::MAX - 1,
];

fn float_edges() -> [f64; 22] {
    [
        0.0,
        -0.0,
        0.5,
        -0.5,
        1.0,
        -1.0,
        2.5,
        -2.5,
        3.0,
        -3.0,
        1e-300,
        -1e-300,
        9_007_199_254_740_992.0,
        9_007_199_254_740_994.0,
        1e308,
        -1e308,
        f64::MAX,
        f64::MIN_POSITIVE,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        -f64::NAN,
    ]
}

/// An int32 state: an edge, or a random int32.
fn int_state(rng: &mut Rng, edge: Option<usize>) -> NumberWord {
    match edge {
        Some(index) => NumberWord::Int(INT_EDGES[index]),
        None => NumberWord::Int(rng.next() as u32 as i32),
    }
}

/// A binary64 or int32 state for a Float64 operation: an edge, a random binary64 of random bits
/// (which covers every exponent and NaN payload), or a random int32.
fn number_state(rng: &mut Rng, edge: Option<usize>) -> NumberWord {
    let edges = float_edges();
    match edge {
        Some(index) if index < edges.len() => NumberWord::Float(edges[index]),
        Some(index) => NumberWord::Int(INT_EDGES[index - edges.len()]),
        None if rng.below(2) == 0 => NumberWord::Float(f64::from_bits(rng.next())),
        None => NumberWord::Int(rng.next() as u32 as i32),
    }
}

/// The states one row is run on: every edge pair, then `cases` random pairs of the domain's kind.
fn int_states(rng: &mut Rng, cases: usize) -> Vec<(NumberWord, NumberWord)> {
    let mut states = Vec::new();
    for left in 0..INT_EDGES.len() {
        for right in 0..INT_EDGES.len() {
            states.push((int_state(rng, Some(left)), int_state(rng, Some(right))));
        }
    }
    for _ in 0..cases {
        states.push((int_state(rng, None), int_state(rng, None)));
    }
    states
}

fn number_states(rng: &mut Rng, cases: usize) -> Vec<(NumberWord, NumberWord)> {
    let count = float_edges().len() + INT_EDGES.len();
    let mut states = Vec::new();
    for left in 0..count {
        for right in 0..count {
            states.push((
                number_state(rng, Some(left)),
                number_state(rng, Some(right)),
            ));
        }
    }
    for _ in 0..cases {
        states.push((number_state(rng, None), number_state(rng, None)));
    }
    states
}

fn states_of(rng: &mut Rng, cases: usize, domain: Domain) -> Vec<(NumberWord, NumberWord)> {
    match domain {
        Domain::Int32 => int_states(rng, cases),
        Domain::Float64 => number_states(rng, cases),
    }
}

pub(crate) fn seed() -> u64 {
    std::env::var("TIER_HOMOMORPHISM_SEED")
        .ok()
        .and_then(|text| u64::from_str_radix(text.trim_start_matches("0x"), 16).ok())
        .unwrap_or(0x5EED_2177)
}

pub(crate) fn cases() -> usize {
    std::env::var("TIER_HOMOMORPHISM_CASES")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(2_000)
}
