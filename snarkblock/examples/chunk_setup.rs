use bench_snarkblock::revoke_per_day;
use snarkblock::ark_serialize::CanonicalSerialize;
use snarkblock::rand::{rngs::StdRng, SeedableRng};
use snarkblock::{agg_chunk_setup, agg_iwf_setup, chunk_setup, issuance_and_wf_setup};
use std::{
    env,
    error::Error,
    fs::{self, File},
    io::{BufWriter, Read, Write},
    path::PathBuf,
    time::Instant,
};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let chunk_size = args
        .next()
        .expect("usage: chunk_setup <chunk_size> <key_dir> [num_pubkeys]")
        .parse()?;
    let key_dir = PathBuf::from(
        args.next()
            .expect("usage: chunk_setup <chunk_size> <key_dir> [num_pubkeys]"),
    );
    assert!(chunk_size > 0);
    fs::create_dir_all(&key_dir)?;
    let mut seed = [0; 32];
    File::open("/dev/urandom")?.read_exact(&mut seed)?;
    let mut rng = StdRng::from_seed(seed);

    if let Some(num_pubkeys) = args.next() {
        let num_pubkeys = num_pubkeys.parse()?;
        let (pk, vk) = issuance_and_wf_setup(&mut rng, num_pubkeys);
        let mut writer =
            BufWriter::new(File::create(key_dir.join(format!("iwf-{num_pubkeys}.pk")))?);
        pk.serialize_uncompressed(&mut writer)?;
        writer.flush()?;
        let mut writer =
            BufWriter::new(File::create(key_dir.join(format!("iwf-{num_pubkeys}.vk")))?);
        vk.serialize_uncompressed(&mut writer)?;
        writer.flush()?;

        let (pk, vk) = agg_iwf_setup(&mut rng);
        let mut writer = BufWriter::new(File::create(key_dir.join("agg-iwf.pk"))?);
        pk.serialize_uncompressed(&mut writer)?;
        writer.flush()?;
        let mut writer = BufWriter::new(File::create(key_dir.join("agg-iwf.vk"))?);
        vk.serialize_uncompressed(&mut writer)?;
        writer.flush()?;

        let entries = env::var("SNARKBLOCK_ENTRIES")
            .unwrap_or_else(|_| (revoke_per_day() * 365).to_string())
            .parse::<usize>()?;
        let num_chunks = (entries.div_ceil(chunk_size) + 2)
            .next_power_of_two()
            .max(16)
            - 2;
        let (pk, vk) = agg_chunk_setup(&mut rng, num_chunks);
        let mut writer = BufWriter::new(File::create(
            key_dir.join(format!("agg-chunk-{num_chunks}.pk")),
        )?);
        pk.serialize_uncompressed(&mut writer)?;
        writer.flush()?;
        let mut writer = BufWriter::new(File::create(
            key_dir.join(format!("agg-chunk-{num_chunks}.vk")),
        )?);
        vk.serialize_uncompressed(&mut writer)?;
        writer.flush()?;
    }

    let start = Instant::now();
    let (pk, vk) = chunk_setup(&mut rng, chunk_size);
    println!(
        "chunk_size={chunk_size} setup_s={:.3} pk_bytes={} vk_bytes={}",
        start.elapsed().as_secs_f64(),
        pk.uncompressed_size(),
        vk.uncompressed_size()
    );

    let mut writer = BufWriter::new(File::create(
        key_dir.join(format!("chunk-{chunk_size}.pk")),
    )?);
    pk.serialize_uncompressed(&mut writer)?;
    writer.flush()?;
    let mut writer = BufWriter::new(File::create(
        key_dir.join(format!("chunk-{chunk_size}.vk")),
    )?);
    vk.serialize_uncompressed(&mut writer)?;
    writer.flush()?;
    Ok(())
}
