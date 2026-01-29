#!/bin/bash
# Test script for Guardian Agent (Rust)

set -e

echo "Testing Guardian Agent (Rust)..."

# Start server in background
echo "Starting server..."
./target/release/guardian-server &
SERVER_PID=$!

# Wait for server to start
sleep 2

# Test health endpoint
echo "Testing health endpoint..."
curl -s http://localhost:8080/health | jq . || echo "Health check failed"

# Test validation endpoint
echo "Testing validation endpoint..."
curl -s -X POST http://localhost:8080/validate \
  -H "Content-Type: application/json" \
  -d '{
    "action": {
      "type": "file_write",
      "resource": "/tmp/test.txt"
    },
    "context": {
      "user_id": "test_user"
    }
  }' | jq . || echo "Validation failed"

# Test metrics endpoint
echo "Testing metrics endpoint..."
curl -s http://localhost:8080/metrics | head -20 || echo "Metrics failed"

# Stop server
echo "Stopping server..."
kill $SERVER_PID 2>/dev/null || true

echo "Tests completed!"

