package bench_test

import (
	"fmt"
	"io"
	"math/big"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"sync"
	"testing"

	"linkg16"

	abr "github.com/akakou/zk-ban-comparisons/ablation"
	"github.com/akakou/zk-ban/snark"
	bls381 "github.com/consensys/gnark-crypto/ecc/bls12-381"
	"github.com/consensys/gnark-crypto/ecc/bls12-381/fr"
	"github.com/consensys/gnark/backend/groth16"
	blsGroth16 "github.com/consensys/gnark/backend/groth16/bls12-381"
	blsCS "github.com/consensys/gnark/constraint/bls12-381"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/frontend/cs/r1cs"
	"golang.org/x/sys/unix"
)

func BenchmarkSync(b *testing.B) {
	b.StopTimer()
	phase := os.Getenv("BENCH_PHASE")
	if phase == "" {
		phase = "all"
	}
	revocations, err := strconv.Atoi(os.Getenv("REVOKE_PER_DAY"))
	if err != nil || revocations < 2*abr.RevocationsPerProof {
		b.Fatalf("REVOKE_PER_DAY must be at least %d", 2*abr.RevocationsPerProof)
	}
	proofCount := revocations / abr.RevocationsPerProof

	keyDir := os.Getenv("CLASSIC_KEY_DIR")
	ccs := new(blsCS.R1CS)
	pk := new(blsGroth16.ProvingKey)
	vk := new(blsGroth16.VerifyingKey)
	if phase == "setup" || keyDir == "" {
		compiled, err := frontend.Compile(snark.EcCurve.ScalarField(), r1cs.NewBuilder, &abr.SyncCircuit{})
		if err != nil {
			b.Fatal(err)
		}
		ccs = compiled.(*blsCS.R1CS)
		pk, vk, err = linkg16.Setup(ccs)
		if err != nil {
			b.Fatal(err)
		}
	}
	if keyDir != "" {
		flags := os.O_RDONLY
		if phase == "setup" {
			if err := os.MkdirAll(keyDir, 0755); err != nil {
				b.Fatal(err)
			}
			flags = os.O_WRONLY | os.O_CREATE | os.O_TRUNC
		}
		for _, item := range []struct {
			name string
			data interface {
				io.ReaderFrom
				io.WriterTo
			}
		}{{"sync.r1cs", ccs}, {"sync.pk", pk}, {"sync.vk", vk}} {
			file, err := os.OpenFile(filepath.Join(keyDir, item.name), flags, 0600)
			if err != nil {
				b.Fatal(err)
			}
			if phase == "setup" {
				_, err = item.data.WriteTo(file)
			} else {
				_, err = item.data.ReadFrom(file)
			}
			file.Close()
			if err != nil {
				b.Fatal(err)
			}
		}
	}
	if phase == "setup" {
		return
	}
	boottime := func() int64 {
		var ts unix.Timespec
		if err := unix.ClockGettime(unix.CLOCK_BOOTTIME, &ts); err != nil {
			b.Fatal(err)
		}
		return ts.Nano()
	}
	var secret fr.Element
	if _, err := secret.SetRandom(); err != nil {
		b.Fatal(err)
	}
	secretInt := secret.BigInt(new(big.Int))

	assignment := &abr.SyncCircuit{SecretKey: secretInt}
	for i := range assignment.Entries {
		tag := big.NewInt(int64(i + 1))
		nym, err := snark.CommitHash(tag, secretInt)
		if err != nil {
			b.Fatal(err)
		}
		assignment.Entries[i] = abr.ClassicRevocationEntry{
			Tag: tag, Nym: new(big.Int).Add(nym, big.NewInt(1)),
		}
	}
	w, err := frontend.NewWitness(assignment, snark.EcCurve.ScalarField())
	if err != nil {
		b.Fatal(err)
	}
	public, err := w.Public()
	if err != nil {
		b.Fatal(err)
	}
	// Match zk-ban's SyncProves worker count and scheduling.
	parallelism := min(8, max(1, runtime.GOMAXPROCS(0)/2))
	prove := func() ([]*blsGroth16.Proof, error) {
		proofs := make([]*blsGroth16.Proof, proofCount)
		proofErrors := make([]error, proofCount)
		var wg sync.WaitGroup
		for worker := 0; worker < min(parallelism, proofCount); worker++ {
			wg.Add(1)
			go func(worker int) {
				defer wg.Done()
				for i := worker; i < proofCount; i += parallelism {
					proof, err := groth16.Prove(ccs, pk, w)
					if err != nil {
						proofErrors[i] = err
						return
					}
					proofs[i] = proof.(*blsGroth16.Proof)
				}
			}(worker)
		}
		wg.Wait()
		for _, err := range proofErrors {
			if err != nil {
				return nil, err
			}
		}
		return proofs, nil
	}
	var proofs []*blsGroth16.Proof
	if phase == "auth" || phase == "verify" {
		proof, err := groth16.Prove(ccs, pk, w)
		if err != nil {
			b.Fatal(err)
		}
		proofs = make([]*blsGroth16.Proof, proofCount)
		for i := range proofs {
			proofs[i] = proof.(*blsGroth16.Proof)
		}
	} else {
		proofs, err = prove()
		if err != nil {
			b.Fatal(err)
		}
	}
	keys := make([]*blsGroth16.VerifyingKey, proofCount)
	known := make([][]fr.Element, proofCount)
	for i := range proofs {
		keys[i] = vk
		// The verifier receives only Tag/Nym values, without SecretKey.
		known[i] = public.Vector().(fr.Vector)[1:]
	}
	shared := []fr.Element{secret}
	linked, err := linkg16.Link(shared, proofs, keys, known)
	if err != nil {
		b.Fatal(err)
	}
	if phase == "verify" && keyDir != "" {
		file, err := os.Create(filepath.Join(keyDir, "signature.bin"))
		if err != nil {
			b.Fatal(err)
		}
		encoder := bls381.NewEncoder(file)
		values := []any{uint32(len(linked.Instances))}
		for i := range linked.Instances {
			proof := &linked.Instances[i]
			values = append(values, &proof.A, &proof.B, &proof.C, &proof.U)
		}
		values = append(values, linked.EqWire.T, linked.EqWire.Rho, linked.EqWire.Sigma)
		for _, value := range values {
			if err := encoder.Encode(value); err != nil {
				b.Fatal(err)
			}
		}
		if err := file.Close(); err != nil {
			b.Fatal(err)
		}
	}

	if phase == "all" || phase == "verify" {
		if err := linkg16.Verify(linked, keys, known); err != nil {
			b.Fatal(err)
		}
	}

	if phase == "all" || phase == "prove" || phase == "sync" {
		var start, end int64
		var trials int
		b.Run("Prove", func(b *testing.B) {
			b.ReportMetric(float64(proofCount), "proofs/op")
			b.ReportMetric(float64(proofCount*abr.RevocationsPerProof), "entries/op")
			b.ReportMetric(float64(min(parallelism, proofCount)), "workers")
			start = boottime()
			for i := 0; i < b.N; i++ {
				_, err := prove()
				if err != nil {
					b.Fatal(err)
				}
			}
			end = boottime()
			trials = b.N
			b.StopTimer()
		})
		fmt.Printf("pid=%d clock=CLOCK_BOOTTIME start_ns=%d end_ns=%d iterations=1 trials=%d latency_s=%.9f\n", os.Getpid(), start, end, trials, float64(end-start)/1e9/float64(trials))
	}
	if phase == "all" || phase == "prove" || phase == "auth" {
		var start, end int64
		var trials int
		b.Run("Link", func(b *testing.B) {
			var proof *linkg16.Proof
			start = boottime()
			for i := 0; i < b.N; i++ {
				proof, err = linkg16.Link(shared, proofs, keys, known)
				if err != nil {
					b.Fatal(err)
				}
			}
			end = boottime()
			trials = b.N
			b.StopTimer()
			if phase == "all" {
				if err := linkg16.Verify(proof, keys, known); err != nil {
					b.Fatal(err)
				}
			}
		})
		fmt.Printf("pid=%d clock=CLOCK_BOOTTIME start_ns=%d end_ns=%d iterations=1 trials=%d latency_s=%.9f\n", os.Getpid(), start, end, trials, float64(end-start)/1e9/float64(trials))
	}
	if phase == "all" || phase == "verify" {
		var start, end int64
		var trials int
		b.Run("Verify", func(b *testing.B) {
			start = boottime()
			for i := 0; i < b.N; i++ {
				if err := linkg16.Verify(linked, keys, known); err != nil {
					b.Fatal(err)
				}
			}
			end = boottime()
			trials = b.N
			b.StopTimer()
		})
		fmt.Printf("pid=%d clock=CLOCK_BOOTTIME start_ns=%d end_ns=%d iterations=1 trials=%d latency_s=%.9f\n", os.Getpid(), start, end, trials, float64(end-start)/1e9/float64(trials))
	}
}
