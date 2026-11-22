use rayon::prelude::*;
use snarkblock::ark_serialize::CanonicalDeserialize;
use snarkblock::test_util::test_rng;
use snarkblock::{chunk_setup, Chunk, ChunkProver, ChunkProvingKey, PrivateId};
use std::{env, error::Error, fs::File, io::BufReader, path::PathBuf, time::Instant};

fn main() -> Result<(), Box<dyn Error>> {
    let mut rng = test_rng();
    let chunk_size = env::var("SNARKBLOCK_CHUNK_SIZE")
        .unwrap_or_else(|_| "64".into())
        .parse::<usize>()?;
    assert!(chunk_size > 0);
    let num_chunks = env::var("SNARKBLOCK_NUM_CHUNKS")
        .unwrap_or_else(|_| (12636 / chunk_size).to_string())
        .parse::<usize>()?;
    assert!(num_chunks > 0);
    let priv_id = PrivateId::gen(&mut rng);
    let chunk = Chunk::gen_with_size(&mut rng, chunk_size);
    let start = Instant::now();
    let proving_key = if let Some(key_dir) = env::var_os("SNARKBLOCK_KEY_DIR") {
        let path = PathBuf::from(key_dir).join(format!("chunk-{chunk_size}.pk"));
        let key = ChunkProvingKey::deserialize_uncompressed(BufReader::new(File::open(path)?))?;
        println!("key_load_s={:.3}", start.elapsed().as_secs_f64());
        key
    } else {
        let (key, _) = chunk_setup(&mut rng, chunk_size);
        println!("key_setup_s={:.3}", start.elapsed().as_secs_f64());
        key
    };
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
    Ok(())
}
