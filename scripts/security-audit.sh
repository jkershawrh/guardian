#!/bin/bash
# Security audit script for Guardian Agent

set -e

echo "🔒 Running security audit for Guardian Agent..."
echo ""

# Check for cargo-audit
if ! command -v cargo-audit &> /dev/null; then
    echo "Installing cargo-audit..."
    cargo install cargo-audit
fi

echo "1. Running cargo audit..."
cargo audit
echo "✅ Cargo audit passed"
echo ""

echo "2. Checking for unsafe code..."
UNSAFE_COUNT=$(grep -r "unsafe" src/ --include="*.rs" | wc -l || echo "0")
if [ "$UNSAFE_COUNT" -eq 0 ]; then
    echo "✅ No unsafe code found"
else
    echo "⚠️  Found $UNSAFE_COUNT instances of 'unsafe' keyword"
    grep -r "unsafe" src/ --include="*.rs" || true
fi
echo ""

echo "3. Checking for cryptographic implementations..."
CRYPTO_FILES=$(grep -l "hmac\|sha2\|aes\|encrypt\|decrypt" src/*.rs 2>/dev/null | wc -l || echo "0")
echo "Found $CRYPTO_FILES files with cryptographic code"
echo "✅ Cryptographic code review recommended"
echo ""

echo "4. Checking for hardcoded secrets..."
SECRET_COUNT=$(grep -ri "password\|secret\|key.*=.*[\"']" src/ --include="*.rs" | grep -v "//" | wc -l || echo "0")
if [ "$SECRET_COUNT" -eq 0 ]; then
    echo "✅ No obvious hardcoded secrets found"
else
    echo "⚠️  Found $SECRET_COUNT potential hardcoded secrets (review recommended)"
fi
echo ""

echo "5. Running clippy security lints..."
cargo clippy --all-targets --all-features -- -D warnings 2>&1 | grep -i "security\|unsafe\|panic" || echo "✅ No security-related clippy warnings"
echo ""

echo "✅ Security audit complete!"
echo ""
echo "Recommendations:"
echo "- Review all cryptographic implementations"
echo "- Ensure all secrets are loaded from environment variables or secure storage"
echo "- Run this audit before each release"

