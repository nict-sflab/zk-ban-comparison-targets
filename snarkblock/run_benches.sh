#!/bin/bash

RUSTFLAGS="-C target-feature=+bmi2,+adx" python3 cargo.py bench -- --sample-size 10
