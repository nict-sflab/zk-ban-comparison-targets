package abration_test

import (
	"fmt"
	"math/big"
	"testing"

	abr "github.com/akakou/zk-ban-comparisons/abration"
	"github.com/akakou/zk-ban/snark"
	"github.com/consensys/gnark-crypto/ecc/bls12-381/fr"
	"github.com/consensys/gnark/frontend"
	"github.com/consensys/gnark/frontend/cs/r1cs"
)

func TestNonRevocationCircuit(t *testing.T) {
	const secret = 17
	ccs, err := frontend.Compile(snark.EcCurve.ScalarField(), r1cs.NewBuilder, &abr.NonRevocationCircuit{})
	if err != nil {
		t.Fatal(err)
	}
	assignment := &abr.NonRevocationCircuit{SecretKey: secret}
	revokedNyms := make([]*big.Int, abr.RevocationsPerProof)
	for i := range assignment.Entries {
		tag := big.NewInt(int64(i + 1))
		nym, err := snark.CommitHash(tag, big.NewInt(secret))
		if err != nil {
			t.Fatal(err)
		}
		revokedNyms[i] = nym
		assignment.Entries[i] = abr.ClassicRevocationEntry{
			Tag: tag, Nym: new(big.Int).Add(nym, big.NewInt(1)),
		}
	}
	w, err := frontend.NewWitness(assignment, snark.EcCurve.ScalarField())
	if err != nil {
		t.Fatal(err)
	}
	if err := ccs.IsSolved(w); err != nil {
		t.Fatal(err)
	}
	public, err := w.Public()
	if err != nil {
		t.Fatal(err)
	}
	values := public.Vector().(fr.Vector)
	shared := fr.NewElement(secret)
	if len(values) != 1+2*abr.RevocationsPerProof || !values[0].Equal(&shared) {
		t.Fatal("SecretKey must be the first public input, followed by every Tag/Nym pair")
	}
	for i, entry := range assignment.Entries {
		var tag, nym fr.Element
		tag.SetBigInt(entry.Tag.(*big.Int))
		nym.SetBigInt(entry.Nym.(*big.Int))
		if !values[1+2*i].Equal(&tag) || !values[2+2*i].Equal(&nym) {
			t.Fatalf("unexpected public input order at entry %d", i)
		}
	}
	for _, index := range []int{0, abr.RevocationsPerProof / 2, abr.RevocationsPerProof - 1} {
		t.Run(fmt.Sprintf("revoked=%d", index), func(t *testing.T) {
			bad := *assignment
			bad.Entries[index].Nym = revokedNyms[index]
			w, err := frontend.NewWitness(&bad, snark.EcCurve.ScalarField())
			if err != nil {
				t.Fatal(err)
			}
			if err := ccs.IsSolved(w); err == nil {
				t.Fatal("accepted a revoked pseudonym")
			}
		})
	}
}
