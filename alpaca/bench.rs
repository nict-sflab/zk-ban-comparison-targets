use alpaca::traits::blocklist::AnonymousBlocklistingScheme;
use alpaca::{BlocklistingScheme, PallasCurve, PastaCurve, VestaCurve};
use ff::Field;
use nova_snark::provider::ipa_pc::EvaluationEngine;
use nova_snark::provider::{PallasEngine, VestaEngine};
use nova_snark::spartan::snark::RelaxedR1CSSNARK;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Write};
use std::time::Instant;
use std::{env, path::PathBuf};

pub const VER_TIMER_FILE: &str = "ver_time.txt";

type Scheme = BlocklistingScheme<
    PallasCurve,
    VestaCurve,
    PallasEngine,
    VestaEngine,
    RelaxedR1CSSNARK<PallasEngine, EvaluationEngine<PallasEngine>>,
    RelaxedR1CSSNARK<VestaEngine, EvaluationEngine<VestaEngine>>,
>;

type Setup = (
    <Scheme as AnonymousBlocklistingScheme>::PublicParams,
    <Scheme as AnonymousBlocklistingScheme>::PublicKey,
    <Scheme as AnonymousBlocklistingScheme>::PublicKey,
    <Scheme as AnonymousBlocklistingScheme>::PublicKey,
    <Scheme as AnonymousBlocklistingScheme>::ProverKey,
    <Scheme as AnonymousBlocklistingScheme>::SecretKey,
    <Scheme as AnonymousBlocklistingScheme>::SecretKey,
    <Scheme as AnonymousBlocklistingScheme>::VerificationKey,
    <Scheme as AnonymousBlocklistingScheme>::VerifierKey,
);

type SyncState = (
    usize,
    <Scheme as AnonymousBlocklistingScheme>::Digest,
    <Scheme as AnonymousBlocklistingScheme>::Cred,
    Option<<Scheme as AnonymousBlocklistingScheme>::UpdatableSyncProof>,
    Option<<Scheme as AnonymousBlocklistingScheme>::UpdatableSyncStatus>,
);

fn measure<T>(trials: usize, mut operation: impl FnMut() -> T) -> T {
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
    let start = boottime();
    let mut result = operation();
    for _ in 1..trials {
        result = operation();
    }
    let end = boottime();
    println!("pid={} clock=CLOCK_BOOTTIME start_ns={start} end_ns={end} iterations=1 trials={trials} latency_s={:.9}",
        std::process::id(), (end - start) as f64 / 1e9 / trials as f64);
    result
}

fn main() {
    let phase = env::args()
        .nth(1)
        .expect("usage: bench <setup|verify|prove|sync|auth> [key_dir]");
    assert!(matches!(
        phase.as_str(),
        "setup" | "verify" | "prove" | "sync" | "auth"
    ));
    let key_dir = PathBuf::from(
        env::args()
            .nth(2)
            .unwrap_or_else(|| "../../bench-data/alpaca".into()),
    );
    if phase == "setup" {
        fs::create_dir_all(&key_dir).unwrap();
    }
    env::set_current_dir(&key_dir).unwrap();
    if phase == "setup" {
        let scheme = Scheme::new();
        let setup = scheme.setup().unwrap();
        let mut writer = BufWriter::new(File::create("setup.bin").unwrap());
        bincode::serialize_into(&mut writer, &setup).unwrap();
        writer.flush().unwrap();
        println!("ALPACA setup saved");
        return;
    }
    let scheme = Scheme::from_preprocessed();
    let (pp, pk_sp, pk_id, pk_r, pk_zksnark, _sk_sp, sk_id, vk_r, vk_zksnark): Setup =
        bincode::deserialize_from(BufReader::new(File::open("setup.bin").unwrap())).unwrap();
    let blocklist_size: usize = env::var("REVOKE_PER_DAY")
        .expect("REVOKE_PER_DAY must be set")
        .parse()
        .unwrap();
    assert!(blocklist_size > 0);
    let public_keys = (&pk_sp, &pk_id, &pk_r, &pk_zksnark);
    println!("Set up complete");

    let mut key_hash = Sha256::new();
    for name in [
        "setup.bin",
        "P",
        "V",
        "GENS",
        "INSTANCE",
        "IVC_PRECOMPUTE",
        "IVC_R1CS",
    ] {
        let mut file = File::open(name).unwrap();
        key_hash.update(name.as_bytes());
        key_hash.update(file.metadata().unwrap().len().to_le_bytes());
        io::copy(&mut file, &mut key_hash).unwrap();
    }
    let cache_header = (2u32, <[u8; 32]>::from(key_hash.finalize()), blocklist_size);
    let measure_sync = phase == "sync" || phase == "prove";
    let cached: Option<SyncState> = if measure_sync {
        None
    } else {
        File::open("sync-state.cache").ok().and_then(|file| {
            let mut reader = BufReader::new(file);
            let header: (u32, [u8; 32], usize) = bincode::deserialize_from(&mut reader).ok()?;
            if header != cache_header {
                return None;
            }
            let state: SyncState = bincode::deserialize_from(reader).ok()?;
            (state.0 == blocklist_size).then_some(state)
        })
    };
    let (len, digest, honest_cred, usync_proof, usync_status) = if let Some(state) = cached {
        println!("ALPACA sync state loaded");
        state
    } else {
        println!("ALPACA synchronizing");
        let mut blocklist = scheme.initialize_blocklist().unwrap();
        let ban_over_signatures = HashMap::new();
        println!("Initialized blocklist");

        let register = || {
            let (k, randomness, commitment) = scheme.register_user1().unwrap();
            let (start_block, signature) = scheme
                .register_idp(sk_id, commitment, blocklist.clone())
                .unwrap();
            scheme
                .register_user2(k, randomness, &commitment, &start_block, signature)
                .unwrap()
        };
        let malicious_cred = register();
        let honest_cred = register();

        while blocklist.len() < blocklist_size {
            let msg = <<PallasCurve as PastaCurve>::Scalar>::random(rand::thread_rng());
            let token = scheme.extract_token(&malicious_cred, &msg).unwrap();
            scheme
                .add_token_to_blocklist(&token, &mut blocklist)
                .unwrap();
        }

        let synchronize = || {
            scheme
                .synchronize(
                    &pp,
                    &pk_id,
                    &pk_sp,
                    &blocklist,
                    &ban_over_signatures,
                    &honest_cred,
                    None,
                    None,
                )
                .unwrap()
        };
        let (usync_proof, usync_status) = if measure_sync {
            measure(1, synchronize)
        } else {
            synchronize()
        };
        let state = (
            blocklist.len(),
            scheme.digest_blocklist(&blocklist).unwrap(),
            honest_cred,
            usync_proof,
            usync_status,
        );
        let mut writer = BufWriter::new(File::create("sync-state.cache.tmp").unwrap());
        bincode::serialize_into(&mut writer, &cache_header).unwrap();
        bincode::serialize_into(&mut writer, &state).unwrap();
        writer.flush().unwrap();
        fs::rename("sync-state.cache.tmp", "sync-state.cache").unwrap();
        println!("ALPACA sync state saved");
        state
    };
    if phase == "sync" {
        return;
    }

    let honest_user_msg = <<PallasCurve as PastaCurve>::Scalar>::random(rand::thread_rng());
    let honest_user_token = scheme
        .extract_token(&honest_cred, &honest_user_msg)
        .unwrap();
    let authorize = || {
        scheme
            .authorize_token(
                &pp,
                &honest_user_token,
                &honest_cred,
                public_keys,
                usync_proof.clone(),
                usync_status.clone(),
            )
            .unwrap()
    };
    if phase == "auth" || phase == "prove" {
        measure(5, authorize);
        return;
    }

    let auth_proof = authorize();
    let mut writer = BufWriter::new(File::create("signature.bin").unwrap());
    bincode::serialize_into(&mut writer, &auth_proof).unwrap();
    writer.flush().unwrap();

    let mut ver_timer_file = OpenOptions::new()
        .append(true)
        .create(true)
        .open(VER_TIMER_FILE)
        .expect("cannot open the file");
    let mut verify_s = 0.0;
    for _ in 0..5 {
        let ver_timer = Instant::now();
        let result = scheme.verify_auth_proof(
            &honest_user_token,
            &honest_user_msg,
            digest,
            &pk_id,
            &pk_sp,
            (&vk_r, &vk_zksnark),
            &auth_proof,
        );
        let ver_elapsed = ver_timer.elapsed();
        verify_s += ver_elapsed.as_secs_f64();
        let verified = result.unwrap();
        assert!(verified, "ALPACA proof verification failed");
        let ver_time_data = format!("{}, {:.4?} \n", len, ver_elapsed.as_secs_f64());
        ver_timer_file
            .write_all(ver_time_data.as_bytes())
            .expect("failed to write to the file");
        println!(
            "ALPACA verify_s={:.6} verified={verified}",
            ver_elapsed.as_secs_f64()
        );
    }
    println!("iterations=1 trials=5 latency_s={:.9}", verify_s / 5.0);
}
