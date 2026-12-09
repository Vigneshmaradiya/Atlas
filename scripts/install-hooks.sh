#!/usr/bin/env sh
# One-time: use the repository's hooks (.githooks) so checks run before every push.
cd "$(dirname "$0")/.." && git config core.hooksPath .githooks && echo "Hooks installed: checks run before each push."
