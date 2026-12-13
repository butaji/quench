//! Without the JIT, no executable code is published.

#[test]
fn executable_code_publication_is_unavailable_without_jit() {
    for level in ["none", "speed", "speed_and_size"] {
        assert!(quench_compiled::jit_backend::target_isa_at(level).is_none());
    }
}
