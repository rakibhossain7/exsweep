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

# a double-click way in, for people who do not want to type
icon="$HOME/Desktop/SafeSweep.command"
if [ ! -e "$icon" ]; then
  printf '#!/bin/sh\nexec "$HOME/.cargo/bin/safesweep"\n' > "$icon" && chmod +x "$icon" && echo "added $icon"
fi
