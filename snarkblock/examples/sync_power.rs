use rayon::prelude::*;
use snarkblock::test_util::test_rng;
use snarkblock::{chunk_setup, Chunk, ChunkProver, PrivateId};

fn main() {
    let mut rng = test_rng();
    let chunk_size = 64;
    let num_chunks = 12636 / chunk_size;
    let priv_id = PrivateId::gen(&mut rng);
    let chunk = Chunk::gen_with_size(&mut rng, chunk_size);
    let (proving_key, _) = chunk_setup(&mut rng, chunk_size);
    let prover = ChunkProver {
        priv_id,
        proving_key,
    };
    let prove = || {
        (0..num_chunks).into_par_iter().for_each(|_| {
            let mut rng = test_rng();
            prover
                .prove(&mut rng, &chunk)
                .expect("couldn't prove chunk");
        });
    };
    let boottime_ns = || {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        assert_eq!(
            unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) },
            0
        );
        ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
    };

    println!(
        "SNARKBlock sync: chunk_size={chunk_size} proofs={num_chunks} entries={} workers={}",
        chunk_size * num_chunks,
        rayon::current_num_threads()
    );
    prove();
    let start = boottime_ns();
    prove();
    let end = boottime_ns();
    println!(
        "pid={} clock=CLOCK_BOOTTIME start_ns={start} end_ns={end} iterations=1",
        std::process::id()
    );
}
