sudo apt update -y
sudo apt upgrade -y

echo "[setup] loading env (cargo + nvm if present)"

# If rustup installed per-user, make sure PATH is loaded (safe even if not present)
if [ -f "${HOME}/.cargo/env" ]; then
  . "${HOME}/.cargo/env"
fi

# Node feature uses nvm; lifecycle commands may not have it sourced automatically
export NVM_DIR="${NVM_DIR:-/usr/local/share/nvm}"
if [ -s "${NVM_DIR}/nvm.sh" ]; then
  . "${NVM_DIR}/nvm.sh"
fi

echo "[setup] ensuring Codex CLI"
if ! command -v npm >/dev/null 2>&1; then
  echo "[setup] error: npm not found (nvm not loaded or node feature missing)"
  exit 1
fi

if ! command -v codex >/dev/null 2>&1; then
  npm i -g @openai/codex
fi

codex --version || true