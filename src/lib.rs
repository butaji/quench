
pub mod block;
pub mod clif;
pub mod kernel;

pub const BIG_STACK: usize = 256 << 20;

pub fn big_stack() -> std::thread::Builder {
    std::thread::Builder::new().stack_size(BIG_STACK)
}
