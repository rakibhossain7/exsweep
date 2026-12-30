#!/bin/sh
# Build the tool and link the skill. Existing skill folders are left alone.
set -e
cd "$(dirname "$0")"
PATH="$HOME/.cargo/bin:$PATH" # a just-installed Rust is not on PATH yet
cargo install --path .
for d in "$HOME/.claude/skills" "$HOME/.agents/skills" "$HOME/.gemini/config/skills"; do
  mkdir -p "$d"
  if [ -e "$d/exsweep" ] || [ -L "$d/exsweep" ]; then
    echo "kept existing $d/exsweep"
  else
    ln -s "$PWD/skill" "$d/exsweep" && echo "linked $d/exsweep"
  fi
done

# a double-click way in, for people who do not want to type
icon="$HOME/Desktop/ExSweep.command"
if [ ! -e "$icon" ]; then
  printf '#!/bin/sh\nexec "$HOME/.cargo/bin/exsweep"\n' > "$icon" && chmod +x "$icon" && echo "added $icon"
fi
