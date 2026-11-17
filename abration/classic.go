package abration

import (
	"github.com/akakou/zk-ban/snark"
	"github.com/consensys/gnark/frontend"
)

type ClassicRevocationEntry struct {
	Tag frontend.Variable
	Nym frontend.Variable
}

type ClassicCircuit struct {
	Entries   []ClassicRevocationEntry `gnark:",public"`
	SecretKey frontend.Variable        `gnark:",secret"`
	Target    ClassicRevocationEntry   `gnark:",public"`
}

func (circuit *ClassicCircuit) Define(api frontend.API) error {
	if err := assertNotRevoked(api, circuit.SecretKey, circuit.Entries); err != nil {
		return err
	}
	return assertNotRevoked(api, circuit.SecretKey, []ClassicRevocationEntry{circuit.Target})
}

const RevocationsPerProof = 1024

// NonRevocationCircuit checks exactly 1024 entries. SecretKey must be the first
// public input so LinkG16 can hide it and link proofs using the same key.
type NonRevocationCircuit struct {
	SecretKey frontend.Variable                           `gnark:",public"`
	Entries   [RevocationsPerProof]ClassicRevocationEntry `gnark:",public"`
}

func (circuit *NonRevocationCircuit) Define(api frontend.API) error {
	return assertNotRevoked(api, circuit.SecretKey, circuit.Entries[:])
}

func assertNotRevoked(api frontend.API, secretKey frontend.Variable, entries []ClassicRevocationEntry) error {
	for _, entry := range entries {
		nym, err := snark.CircuitHash(api, entry.Tag, secretKey)
		if err != nil {
			return err
		}

		api.AssertIsDifferent(nym, entry.Nym)
	}

	return nil
}
