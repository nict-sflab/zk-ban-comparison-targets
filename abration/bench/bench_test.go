package bench_test

import (
	"math/big"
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
)

// Link and Verify operate on T copies of one proof checking 1024 entries.
const T = 18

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

	// Generate one proof and copy it T times, outside all three measurements.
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
	baseProof, err := groth16.Prove(ccs, pk, w)
	if err != nil {
		b.Fatal(err)
	}
	proofs := make([]*blsGroth16.Proof, T)
	keys := make([]*blsGroth16.VerifyingKey, T)
	known := make([][]fr.Element, T)
	for i := range proofs {
		proofCopy := *baseProof.(*blsGroth16.Proof)
		proofs[i], keys[i] = &proofCopy, vk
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
		var proof groth16.Proof
		for i := 0; i < b.N; i++ {
			proof, err = groth16.Prove(ccs, pk, w)
			if err != nil {
				b.Fatal(err)
			}
		}
		b.StopTimer()
		if err := groth16.Verify(proof, vk, public); err != nil {
			b.Fatal(err)
		}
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
