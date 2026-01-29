#!/bin/bash
# Build script for Guardian Agent (Rust)

set -e

echo "Building Guardian Agent (Rust)..."

# Build Python bindings if requested
if [ "$1" == "python" ]; then
    echo "Building Python bindings..."
    cargo build --release --features python
    echo "Python bindings built successfully!"
    echo "To install: pip install target/release/libguardian.so"
else
    # Build server
    echo "Building server..."
    cargo build --release --features server
    echo "Server built successfully!"
    echo "Binary: target/release/guardian-server"
fi

