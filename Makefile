# Makefile for Guardian Agent (Rust)

.PHONY: build build-release build-python test clean run docker-build

# Build debug version
build:
	cargo build

# Build release version
build-release:
	cargo build --release --features server

# Build Python bindings
build-python:
	cargo build --release --features python

# Run tests
test:
	cargo test

# Clean build artifacts
clean:
	cargo clean

# Run server
run: build-release
	./target/release/guardian-server

# Build Docker image
docker-build:
	docker build -t guardian:latest .

# Run Docker container
docker-run: docker-build
	docker run -p 8080:8080 guardian:latest

# Format code
fmt:
	cargo fmt

# Check code
check:
	cargo check
	cargo clippy

# Benchmark
bench:
	cargo bench

