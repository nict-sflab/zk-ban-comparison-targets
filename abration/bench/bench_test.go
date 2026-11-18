package bench_test

import (
	"math/big"
	"os"
	"runtime"
	"sync"
	"testing"

	"linkg16"

	abr "github.com/akakou/zk-ban-comparisons/abration"
	"github.com/akakou/zk-ban/snark"
	"github.com/consensys/gnark-crypto/ecc/bls12-381/fr"
	"github.com/consensys/gnark/backend/groth16"
	blsGroth16 "github.com/consensys/gnark/backend/groth16/bls12-381"
	blsCS "github.com/consensys/gnark/constraint/bls12-381"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/frontend/cs/r1cs"
	"golang.org/x/sys/unix"
)

const T = 12636 / abr.RevocationsPerProof

func BenchmarkNonRevocation(b *testing.B) {
	var secret fr.Element
	if _, err := secret.SetRandom(); err != nil {
		b.Fatal(err)
	}
	secretInt := secret.BigInt(new(big.Int))
	ccs, err := frontend.Compile(snark.EcCurve.ScalarField(), r1cs.NewBuilder, &abr.NonRevocationCircuit{})
	if err != nil {
		b.Fatal(err)
	}
	pk, vk, err := linkg16.Setup(ccs.(*blsCS.R1CS))
	if err != nil {
		b.Fatal(err)
	}

	assignment := &abr.NonRevocationCircuit{SecretKey: secretInt}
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
	// Match zk-ban's ProveNonRevocations worker count and scheduling.
	parallelism := min(8, max(1, runtime.GOMAXPROCS(0)/2))
	prove := func() ([]*blsGroth16.Proof, error) {
		proofs := make([]*blsGroth16.Proof, T)
		proofErrors := make([]error, T)
		var wg sync.WaitGroup
		for worker := 0; worker < min(parallelism, T); worker++ {
			wg.Add(1)
			go func(worker int) {
				defer wg.Done()
				for i := worker; i < T; i += parallelism {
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
	proofs, err := prove()
	if err != nil {
		b.Fatal(err)
	}
	keys := make([]*blsGroth16.VerifyingKey, T)
	known := make([][]fr.Element, T)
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
	if err := linkg16.Verify(linked, keys, known); err != nil {
		b.Fatal(err)
	}

	b.Run("Prove", func(b *testing.B) {
		b.ReportMetric(T, "proofs/op")
		b.ReportMetric(T*abr.RevocationsPerProof, "entries/op")
		b.ReportMetric(float64(min(parallelism, T)), "workers")
		var start, end unix.Timespec
		if err := unix.ClockGettime(unix.CLOCK_BOOTTIME, &start); err != nil {
			b.Fatal(err)
		}
		for i := 0; i < b.N; i++ {
			_, err := prove()
			if err != nil {
				b.Fatal(err)
			}
		}
		if err := unix.ClockGettime(unix.CLOCK_BOOTTIME, &end); err != nil {
			b.Fatal(err)
		}
		b.StopTimer()
		b.Logf("pid=%d clock=CLOCK_BOOTTIME start_ns=%d end_ns=%d iterations=%d", os.Getpid(), start.Nano(), end.Nano(), b.N)
	})
	b.Run("Link", func(b *testing.B) {
		var proof *linkg16.Proof
		for i := 0; i < b.N; i++ {
			proof, err = linkg16.Link(shared, proofs, keys, known)
			if err != nil {
				b.Fatal(err)
			}
		}
		b.StopTimer()
		if err := linkg16.Verify(proof, keys, known); err != nil {
			b.Fatal(err)
		}
	})
	b.Run("Verify", func(b *testing.B) {
		for i := 0; i < b.N; i++ {
			if err := linkg16.Verify(linked, keys, known); err != nil {
				b.Fatal(err)
			}
		}
	})
}
