#!/bin/bash
set -e

# Run from anywhere: the binary defaults to this checkout's release build, and
# the capture database goes to a throwaway data dir (override with WIRECLAW_BIN /
# WIRECLAW_DATA_DIR).
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WIRECLAW_BIN="${WIRECLAW_BIN:-$SCRIPT_DIR/target/release/wireclaw}"
if [ -z "${WIRECLAW_DATA_DIR:-}" ]; then
    WIRECLAW_DATA_DIR="$(mktemp -d)"
    trap 'rm -rf "$WIRECLAW_DATA_DIR"' EXIT
fi
export WIRECLAW_DATA_DIR
LOG_FILE="${TMPDIR:-/tmp}/wireclaw_https.log"

# Clean up
rm -f "$WIRECLAW_DATA_DIR/sessions/https_test.db" "$LOG_FILE"

# Start proxy in background, capture PID
"$WIRECLAW_BIN" capture --session https_test --verbose --addr 127.0.0.1:9090 > "$LOG_FILE" 2>&1 &
PROXY_PID=$!
echo "Proxy PID: $PROXY_PID"

# Wait for it to bind
sleep 2

# Check it's running
if ! kill -0 $PROXY_PID 2>/dev/null; then
    echo "Proxy died immediately"
    cat "$LOG_FILE"
    exit 1
fi

# Send a request through it to an HTTPS endpoint
echo "Sending HTTPS request..."
curl -s -x http://127.0.0.1:9090 https://httpbin.org/get 2>&1 | head -5 || true

sleep 1

# Kill proxy
kill $PROXY_PID 2>/dev/null || true
wait $PROXY_PID 2>/dev/null || true

# Show logs
echo "=== Proxy logs ==="
cat "$LOG_FILE"

# Show DB contents
echo "=== DB contents ==="
"$WIRECLAW_BIN" list --session https_test --limit 5
