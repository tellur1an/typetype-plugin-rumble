#!/usr/bin/env bash
set -euo pipefail

BASE_URL="${1:-http://localhost:8080/api}"
WASM="${2:-$(dirname "$0")/target/wasm32-unknown-unknown/release/typetype_plugin_rumble.wasm}"

if [[ ! -f "$WASM" ]]; then
  echo "WASM file not found: $WASM" >&2
  exit 1
fi

read -rp "TypeType admin email/username: " IDENT
read -rsp "Password: " PASS
echo

LOGIN_BODY=$(jq -n --arg id "$IDENT" --arg pw "$PASS" '{identifier: $id, password: $pw}')
TOKEN=$(curl -fsSL -X POST "$BASE_URL/auth/login" \
  -H "Content-Type: application/json" \
  -d "$LOGIN_BODY" | jq -r '.accessToken // empty')

if [[ -z "$TOKEN" ]]; then
  echo "Login failed." >&2
  exit 1
fi

TMP_RESP=$(mktemp)
TMP_PAYLOAD=$(mktemp)
trap 'rm -f "$TMP_RESP" "$TMP_PAYLOAD"' EXIT

{
  printf '{"wasm":"'
  base64 -w0 "$WASM"
  printf '"}'
} > "$TMP_PAYLOAD"

HTTP_CODE=$(curl -sS -o "$TMP_RESP" -w "%{http_code}" -X POST "$BASE_URL/admin/plugins/upload" \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  --data-binary @"$TMP_PAYLOAD")

if [[ "$HTTP_CODE" == "200" ]]; then
  echo "Installed:"
  jq . "$TMP_RESP"
  exit 0
fi

if [[ "$HTTP_CODE" != "409" ]] || [[ "$(jq -r '.code // empty' "$TMP_RESP")" != "plugin_approval_required" ]]; then
  echo "Upload failed (HTTP $HTTP_CODE):" >&2
  cat "$TMP_RESP" >&2
  echo >&2
  exit 1
fi

echo "Requested host policy:"
jq '.policy' "$TMP_RESP"
read -rp "Approve and install? [y/N] " CONFIRM
if [[ ! "$CONFIRM" =~ ^[Yy]$ ]]; then
  echo "Aborted."
  exit 1
fi

POLICY=$(jq -c '.policy' "$TMP_RESP")
{
  printf '{"wasm":"'
  base64 -w0 "$WASM"
  printf '","approve":%s}' "$POLICY"
} > "$TMP_PAYLOAD"

curl -fsSL -X POST "$BASE_URL/admin/plugins/upload" \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  --data-binary @"$TMP_PAYLOAD" | jq .
