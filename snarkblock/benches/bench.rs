use bench_snarkblock::revoke_per_day;
use snarkblock::ark_serialize::{CanonicalDeserialize, CanonicalSerialize};
use snarkblock::test_util::{rand_issuance, test_rng};
use snarkblock::{
    agg_chunk_setup, agg_iwf_setup, chunk_setup, issuance_and_wf_setup, AggChunkProver,
    AggChunkVerifier, AggIwfProver, AggIwfVerifier, BlocklistCom, Chunk, ChunkPreparer, ChunkProof,
    ChunkProver, IssuanceAndWfProver, PreparedChunk, PrivateId, SnarkblockProof,
    SnarkblockVerifier,
};

use std::{
    env,
    fs::{self, File},
    io::BufReader,
    path::{Path, PathBuf},
};

use criterion::{criterion_group, criterion_main, Criterion};
use rayon::prelude::*;

fn measure(mut prove: impl FnMut()) {
    let trials = env::var("BENCH_TRIALS")
        .unwrap_or_else(|_| "1".into())
        .parse::<usize>()
        .expect("invalid BENCH_TRIALS");
    assert!(trials > 0);
    let boottime = || {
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
    prove();
    let start = boottime();
    for _ in 0..trials {
        prove();
    }
    let end = boottime();
    println!(
        "pid={} clock=CLOCK_BOOTTIME start_ns={start} end_ns={end} iterations=1 trials={trials} latency_s={:.9}",
        std::process::id(), (end - start) as f64 / 1e9 / trials as f64
    );
}

fn load_key<T: CanonicalDeserialize>(key_dir: &Path, name: &str) -> T {
    let path = key_dir.join(name);
    T::deserialize_uncompressed(BufReader::new(
        File::open(&path)
            .unwrap_or_else(|err| panic!("couldn't open key {}: {err}", path.display())),
    ))
    .expect("couldn't load key")
}

fn chunk_proof(_c: &mut Criterion) {
    let phase = env::var("BENCH_PHASE").unwrap_or_else(|_| "all".into());
    if phase == "verify" || phase == "auth" {
        return;
    }

    let mut rng = test_rng();
    let priv_id = PrivateId::gen(&mut rng);

    let chunk_size = env::var("SNARKBLOCK_CHUNK_SIZE")
        .unwrap_or_else(|_| "90".into())
        .parse::<usize>()
        .expect("invalid SNARKBLOCK_CHUNK_SIZE");
    assert!(chunk_size > 0);
    let num_chunks = env::var("SNARKBLOCK_NUM_CHUNKS")
        .unwrap_or_else(|_| (revoke_per_day() / chunk_size).to_string())
        .parse::<usize>()
        .expect("invalid SNARKBLOCK_NUM_CHUNKS");
    assert!(num_chunks > 0);
    let chunk = Chunk::gen_with_size(&mut rng, chunk_size);
    let chunk_pk = if let Some(key_dir) = env::var_os("SNARKBLOCK_KEY_DIR") {
        load_key(&PathBuf::from(key_dir), &format!("chunk-{chunk_size}.pk"))
    } else {
        assert!(
            env::var("BENCH_PHASE").is_err(),
            "SNARKBLOCK_KEY_DIR is required"
        );
        chunk_setup(&mut rng, chunk_size).0
    };
    let chunk_prover = ChunkProver {
        priv_id,
        proving_key: chunk_pk,
    };

    let prove = || {
        (0..num_chunks).into_par_iter().for_each(|_| {
            let mut rng = test_rng();
            chunk_prover
                .prove(&mut rng, &chunk)
                .expect("couldn't prove chunk");
        });
    };
    measure(prove);
}
fn full_attestation(c: &mut Criterion) {
    let phase = env::var("BENCH_PHASE").unwrap_or_else(|_| "all".into());
    if phase == "sync" {
        return;
    }
    assert!(
        matches!(phase.as_str(), "all" | "verify" | "prove" | "auth"),
        "invalid BENCH_PHASE"
    );
    assert!(
        phase == "all" || env::var_os("SNARKBLOCK_KEY_DIR").is_some(),
        "SNARKBLOCK_KEY_DIR is required"
    );

    let mut rng = test_rng();

    let head_chunk_size = env::var("SNARKBLOCK_HEAD_CHUNK_SIZE")
        .unwrap_or_else(|_| "731".into())
        .parse::<usize>()
        .expect("invalid SNARKBLOCK_HEAD_CHUNK_SIZE");
    assert!(head_chunk_size > 0);
    let entries = env::var("SNARKBLOCK_ENTRIES")
        .unwrap_or_else(|_| (revoke_per_day() * 365).to_string())
        .parse::<usize>()
        .expect("invalid SNARKBLOCK_ENTRIES");
    let num_head_chunks = (entries.div_ceil(head_chunk_size) + 2)
        .next_power_of_two()
        .max(16)
        - 2;

    let num_pubkeys = 1;

    let priv_id = PrivateId::gen(&mut rng);
    let blocklist_elem = priv_id.gen_blocklist_elem(&mut rng);
    let (pubkeys, signers_pubkey_idx, sig, priv_id_opening) =
        rand_issuance(&mut rng, priv_id, num_pubkeys);

    let blocklist_head_chunk = Chunk::gen_with_size(&mut rng, head_chunk_size);

    let key_dir = env::var_os("SNARKBLOCK_KEY_DIR").map(PathBuf::from);
    let stored_keys = key_dir.as_ref().filter(|_| phase != "verify");
    eprintln!("SNARKBlock {phase}: preparing keys for {entries} entries, {num_head_chunks} head chunks");
    let (iwf_pk, iwf_vk) = if let Some(key_dir) = stored_keys {
        (
            load_key(key_dir, &format!("iwf-{num_pubkeys}.pk")),
            load_key(key_dir, &format!("iwf-{num_pubkeys}.vk")),
        )
    } else {
        issuance_and_wf_setup(&mut rng, num_pubkeys)
    };
    let (agg_iwf_pk, agg_iwf_vk) = if let Some(key_dir) = stored_keys {
        (
            load_key(key_dir, "agg-iwf.pk"),
            load_key(key_dir, "agg-iwf.vk"),
        )
    } else {
        agg_iwf_setup(&mut rng)
    };
    let (head_chunk_pk, head_chunk_vk) = if let Some(key_dir) = stored_keys {
        (
            load_key(key_dir, &format!("chunk-{head_chunk_size}.pk")),
            load_key(key_dir, &format!("chunk-{head_chunk_size}.vk")),
        )
    } else {
        chunk_setup(&mut rng, head_chunk_size)
    };
    let (agg_head_chunk_pk, agg_head_chunk_vk) = if let Some(key_dir) = stored_keys {
        (
            load_key(key_dir, &format!("agg-chunk-{num_head_chunks}.pk")),
            load_key(key_dir, &format!("agg-chunk-{num_head_chunks}.vk")),
        )
    } else {
        agg_chunk_setup(&mut rng, num_head_chunks)
    };
    eprintln!("SNARKBlock {phase}: keys ready");

    let iwf_prover = IssuanceAndWfProver {
        priv_id,
        pubkeys: pubkeys.clone(),
        signers_pubkey_idx,
        priv_id_opening: priv_id_opening.clone(),
        sig: sig.clone(),
        proving_key: iwf_pk,
    };
    let agg_iwf_prover = AggIwfProver {
        priv_id,
        circuit_verif_key: iwf_vk.clone(),
        agg_proving_key: agg_iwf_pk,
    };
    let agg_iwf_verifier = AggIwfVerifier {
        pubkeys: pubkeys.clone(),
        circuit_verif_key: iwf_vk,
        agg_verif_key: agg_iwf_vk,
    };
    let head_chunk_prover = ChunkProver {
        priv_id,
        proving_key: head_chunk_pk,
    };
    let head_chunk_preparer = ChunkPreparer {
        verif_key: head_chunk_vk.clone(),
    };
    let agg_head_chunk_prover = AggChunkProver {
        priv_id,
        circuit_verif_key: head_chunk_vk.clone(),
        agg_proving_key: agg_head_chunk_pk.clone(),
    };
    let agg_head_chunk_verifier = AggChunkVerifier {
        circuit_verif_key: head_chunk_vk,
        agg_verif_key: agg_head_chunk_vk,
    };
    let snarkblock_verifier = SnarkblockVerifier {
        agg_chunk_verifiers: vec![agg_head_chunk_verifier],
        agg_iwf_verifier,
    };

    let mut prepared_head_chunks: Vec<PreparedChunk> = {
        let prepared_chunk = head_chunk_preparer
            .prepare(&blocklist_head_chunk)
            .expect("couldn't prepare chunk");
        vec![prepared_chunk; num_head_chunks]
    };

    let blocklist_head_com =
        BlocklistCom::from_prepared_chunks(&mut prepared_head_chunks, &agg_head_chunk_pk);
    eprintln!("SNARKBlock {phase}: blocklist commitment ready");

    let mut head_chunk_proofs: Vec<ChunkProof> = {
        let proof = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .expect("couldn't create chunk preparation pool")
            .install(|| head_chunk_prover.prove(&mut rng, &blocklist_head_chunk))
            .expect("couldn't prove chunk");
        vec![proof; num_head_chunks]
    };

    let attest = || {
        let base_iwf_proof = iwf_prover
            .prove(&mut rng, blocklist_elem)
            .expect("couldn't prove base IWF");
        let agg_iwf_proof = agg_iwf_prover
            .prove(&mut rng, &base_iwf_proof)
            .expect("couldn't prove IWF HiCIAP");
        let agg_head_chunk_proof = agg_head_chunk_prover
            .prove(&mut rng, &mut head_chunk_proofs, &mut prepared_head_chunks)
            .expect("couldn't prove HiCIAP over head chunks");
        let _proof = SnarkblockProof::new(&mut rng, agg_iwf_proof, vec![agg_head_chunk_proof]);
    };
    if phase != "verify" {
        measure(attest);
        if phase != "all" {
            return;
        }
    }

    let agg_head_chunk_proof = agg_head_chunk_prover
        .prove(&mut rng, &mut head_chunk_proofs, &mut prepared_head_chunks)
        .expect("couldn't prove HiCIAP over head chunks");
    let agg_iwf_proof = {
        let base_iwf_proof = iwf_prover
            .prove(&mut rng, blocklist_elem)
            .expect("couldn't prove base IWF");
        agg_iwf_prover
            .prove(&mut rng, &base_iwf_proof)
            .expect("couldn't prove IWF HiCIAP")
    };

    let snarkblock_proof = SnarkblockProof::new(
        &mut rng,
        agg_iwf_proof.clone(),
        vec![agg_head_chunk_proof.clone()],
    );

    if phase == "verify" {
        let mut signature = Vec::new();
        snarkblock_proof
            .serialize(&mut signature)
            .expect("couldn't serialize signature");
        fs::write(key_dir.as_ref().unwrap().join("signature.bin"), signature)
            .expect("couldn't save signature");
    }

    let verify = || {
        assert!(snarkblock_verifier
            .verify(
                vec![blocklist_head_com.clone()],
                &blocklist_elem,
                snarkblock_proof.clone(),
            )
            .unwrap());
    };
    if phase == "verify" {
        eprintln!("SNARKBlock verify: proof ready; starting verification");
        measure(verify);
        return;
    }

    c.bench_function(
        &format!(
            "Verifying 1 SB proof [buf,nc={},cs={},np={}]",
            num_head_chunks, head_chunk_size, num_pubkeys
        ),
        |b| b.iter(verify),
    );
}

criterion_group!(benches, chunk_proof, full_attestation);
criterion_main!(benches);
