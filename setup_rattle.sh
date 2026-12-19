#!/usr/bin/env bash
# Clones Rattle at the commit this benchmark was measured with into
# ./rattle-checkout and builds it from source. The build took about 4.5 hours
# on 8 cores. Safe to rerun: a finished build is kept.
#
# Already have a built Rattle? Link it instead:
#   ln -s /path/to/your/rattle-clone rattle-checkout
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
[[ -d "$HOME/.cargo/bin" ]] && PATH="$HOME/.cargo/bin:$PATH"
COMMIT=3237c1496bb7566637d2bacf51c67d8c984d4e56

[[ "$(uname -s)" == Linux && "$(uname -m)" == x86_64 ]] || { echo "Rattle needs x86-64 Linux"; exit 1; }
grep -q avx2 /proc/cpuinfo || { echo "Rattle needs a CPU with AVX2"; exit 1; }
for tool in gcc git bazel rustup; do
  command -v $tool >/dev/null || { echo "missing: $tool (see README.md)"; exit 1; }
done

if [[ ! -e rattle-checkout ]]; then
  git init -q rattle-checkout
  git -C rattle-checkout fetch -q --depth 1 https://github.com/anthropics/rattle.git $COMMIT
  git -C rattle-checkout checkout -q FETCH_HEAD
fi
if [[ -x rattle-checkout/rattle/build/rattle ]]; then echo "Rattle is already built"; exit 0; fi
(cd rattle-checkout/antt && rustup target add x86_64-unknown-linux-musl)
cd rattle-checkout/rattle && ./bootstrap.sh
