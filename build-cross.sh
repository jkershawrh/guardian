#!/bin/bash
# Cross-platform build script for Guardian Agent (Rust)

set -e

PLATFORMS=(
    "x86_64-unknown-linux-gnu"
    "aarch64-unknown-linux-gnu"
    "x86_64-apple-darwin"
    "aarch64-apple-darwin"
    "x86_64-pc-windows-msvc"
)

echo "Building Guardian Agent for multiple platforms..."

# Install targets
for platform in "${PLATFORMS[@]}"; do
    echo "Installing target: $platform"
    rustup target add $platform || true
done

# Build for each platform
for platform in "${PLATFORMS[@]}"; do
    echo "Building for $platform..."
    cargo build --release --target $platform --features server || echo "Failed to build for $platform"
done

echo "Build complete! Binaries are in target/*/release/"

