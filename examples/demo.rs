#[repr(C)]
struct Sample {
    bytes: [u8; 24],
    counter: u32,
    marker: u64,
}

#[inline(never)]
fn inspect_sample(seed: u32) -> u64 {
    let mut sample = Sample { bytes: [0; 24], counter: seed, marker: 42 };
    sample.bytes[0] = 65;
    std::hint::black_box(&mut sample);
    sample.counter as u64 + sample.marker
}
fn main() { println!("{}", inspect_sample(7)); }
