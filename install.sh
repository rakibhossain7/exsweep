#!/bin/sh
# Build the tool and link the skill. Existing skill folders are left alone.
set -e
cd "$(dirname "$0")"
cargo install --path .
for d in "$HOME/.claude/skills" "$HOME/.agents/skills" "$HOME/.gemini/config/skills"; do
  mkdir -p "$d"
  if [ -e "$d/safesweep" ] || [ -L "$d/safesweep" ]; then
    echo "kept existing $d/safesweep"
  else
    ln -s "$PWD/skill" "$d/safesweep" && echo "linked $d/safesweep"
  fi
done
