# Multi-stage build for Guardian Agent (Rust)
FROM rust:1.75-slim AS builder

# Install build dependencies
RUN apt-get update && apt-get install -y \
    pkg-config \
    libssl-dev \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Copy manifests
COPY Cargo.toml Cargo.lock ./

# Copy source
COPY src ./src

# Build release
RUN cargo build --release --features server

# Runtime stage
FROM debian:bookworm-slim

# Install runtime dependencies
RUN apt-get update && apt-get install -y \
    ca-certificates \
    libssl3 \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Copy binary from builder
COPY --from=builder /app/target/release/guardian /usr/local/bin/guardian

# Create log directory
RUN mkdir -p /var/lib/guardian

# Use non-root user
RUN useradd -r -u 1000 guardian && \
    chown -R guardian:guardian /app /var/lib/guardian

USER guardian

# Expose port
EXPOSE 8080

# Run server
CMD ["guardian"]

