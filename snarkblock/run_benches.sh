#!/bin/bash

source "$(dirname "$0")/../bench.env"

RUSTFLAGS="-C target-feature=+bmi2,+adx" python3 cargo.py bench -- --sample-size 10
