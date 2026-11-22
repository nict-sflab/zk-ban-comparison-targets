use snarkblock::ark_serialize::CanonicalDeserialize;
use snarkblock::test_util::{rand_issuance, test_rng};
use snarkblock::{
    agg_chunk_setup, agg_iwf_setup, chunk_setup, issuance_and_wf_setup, AggChunkProver,
    AggChunkVerifier, AggIwfProver, AggIwfVerifier, BlocklistCom, Chunk, ChunkPreparer, ChunkProof,
    ChunkProver, ChunkProvingKey, ChunkVerifKey, IssuanceAndWfProver, IssuanceAndWfProvingKey,
    IssuanceAndWfVerifKey, PreparedChunk, PrivateId, SnarkblockProof, SnarkblockVerifier,
};

use std::{env, fs::File, io::BufReader, path::PathBuf};

use criterion::{criterion_group, criterion_main, Criterion};
use rayon::prelude::*;

fn chunk_proof(c: &mut Criterion) {
    let mut rng = test_rng();
    let priv_id = PrivateId::gen(&mut rng);

    let chunk_size = 92;
    let num_chunks = 9175 / chunk_size;
    // failed
    // let chunk_size = 93;
    // let num_chunks = 8;
    let chunk = Chunk::gen_with_size(&mut rng, chunk_size);

    let (chunk_pk, _) = chunk_setup(&mut rng, chunk_size);
    let chunk_prover = ChunkProver {
        priv_id,
        proving_key: chunk_pk,
    };

    c.bench_function(
        &format!("Proving {} chunk(s) [cs={}]", num_chunks, chunk_size),
        |b| {
            b.iter(|| {
                // Do num_chunks chunk proofs in parallel
                (0..num_chunks).into_par_iter().for_each(|_| {
                    let mut rng = test_rng();
                    chunk_prover
                        .prove(&mut rng, &chunk)
                        .expect("couldn't prove chunk");
                })
            })
        },
    );
}
fn full_attestation(c: &mut Criterion) {
    let mut rng = test_rng();

    let head_chunk_size = env::var("SNARKBLOCK_HEAD_CHUNK_SIZE")
        .unwrap_or_else(|_| "731".into())
        .parse::<usize>()
        .expect("invalid SNARKBLOCK_HEAD_CHUNK_SIZE");
    assert!(head_chunk_size > 0);
    let num_head_chunks = (3_348_875usize.div_ceil(head_chunk_size) + 2)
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
    let (iwf_pk, iwf_vk) = if let Some(key_dir) = &key_dir {
        let pk = File::open(key_dir.join(format!("iwf-{num_pubkeys}.pk")))
            .expect("couldn't open issuance proving key");
        let vk = File::open(key_dir.join(format!("iwf-{num_pubkeys}.vk")))
            .expect("couldn't open issuance verification key");
        (
            IssuanceAndWfProvingKey::deserialize_uncompressed(BufReader::new(pk))
                .expect("couldn't load issuance proving key"),
            IssuanceAndWfVerifKey::deserialize_uncompressed(BufReader::new(vk))
                .expect("couldn't load issuance verification key"),
        )
    } else {
        issuance_and_wf_setup(&mut rng, num_pubkeys)
    };
    let (agg_iwf_pk, agg_iwf_vk) = agg_iwf_setup(&mut rng);
    let (head_chunk_pk, head_chunk_vk) = if let Some(key_dir) = &key_dir {
        let pk = File::open(key_dir.join(format!("chunk-{head_chunk_size}.pk")))
            .expect("couldn't open chunk proving key");
        let vk = File::open(key_dir.join(format!("chunk-{head_chunk_size}.vk")))
            .expect("couldn't open chunk verification key");
        (
            ChunkProvingKey::deserialize_uncompressed(BufReader::new(pk))
                .expect("couldn't load chunk proving key"),
            ChunkVerifKey::deserialize_uncompressed(BufReader::new(vk))
                .expect("couldn't load chunk verification key"),
        )
    } else {
        chunk_setup(&mut rng, head_chunk_size)
    };
    let (agg_head_chunk_pk, agg_head_chunk_vk) = agg_chunk_setup(&mut rng, num_head_chunks);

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

    let mut head_chunk_proofs: Vec<ChunkProof> = {
        let proof = rayon::ThreadPoolBuilder::new()
            .num_threads(1)
            .build()
            .expect("couldn't create chunk preparation pool")
            .install(|| head_chunk_prover.prove(&mut rng, &blocklist_head_chunk))
            .expect("couldn't prove chunk");
        vec![proof; num_head_chunks]
    };

    c.bench_function(
        &format!(
            "Proving 1 SB attestation [nc={},cs={},np={}]",
            num_head_chunks, head_chunk_size, num_pubkeys
        ),
        |b| {
            b.iter(|| {
                let agg_iwf_proof = {
                    let base_iwf_proof = iwf_prover
                        .prove(&mut rng, blocklist_elem)
                        .expect("couldn't prove base IWF");
                    agg_iwf_prover
                        .prove(&mut rng, &base_iwf_proof)
                        .expect("couldn't prove IWF HiCIAP")
                };

                let agg_head_chunk_proof = agg_head_chunk_prover
                    .prove(&mut rng, &mut head_chunk_proofs, &mut prepared_head_chunks)
                    .expect("couldn't prove HiCIAP over head chunks");

                let _snarkblock_proof =
                    SnarkblockProof::new(&mut rng, agg_iwf_proof, vec![agg_head_chunk_proof]);
            })
        },
    );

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

    c.bench_function(
        &format!(
            "Verifying 1 SB proof [buf,nc={},cs={},np={}]",
            num_head_chunks, head_chunk_size, num_pubkeys
        ),
        |b| {
            b.iter(|| {
                assert!(snarkblock_verifier
                    .verify(
                        vec![blocklist_head_com.clone()],
                        &blocklist_elem,
                        snarkblock_proof.clone(),
                    )
                    .unwrap());
            })
        },
    );
}

criterion_group!(benches, full_attestation);
// criterion_group!(benches, chunk_proof);
criterion_main!(benches);
