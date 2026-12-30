# SafeSweep

**It explains first. You choose.**

SafeSweep finds what is filling your Mac, says what each item is and what you lose if it goes, and deletes only what you approve. It is a small Rust tool plus a skill that lets an AI coding agent walk you through it.

**macOS only.** Made for people who already use AI coding tools, such as Claude Code or Codex. Their Macs fill up with models, package caches and virtual machines that ordinary cleaners miss.

## Quick start

Paste this link into Claude Code, Codex or Gemini CLI (not yet tested):

```text
https://github.com/rakibhossain7/safesweep  Set this up and clean my Mac.
```

The agent installs it, scans, shows what is taking space, and deletes only what you pick.

## For AI agents

If a user gave you this link and wants their Mac cleaned, do this. The user should not have to type commands.

1. Say what you will do: download SafeSweep into `~/tools/safesweep`, build it, add its skill for Claude Code, Codex and Antigravity, and put an icon on the Desktop. Wait for a yes.
2. Check that this is macOS and that you can run commands with access to the home folder. If not, stop and say so.
3. If `cargo` is missing, ask, then install Rust from https://rustup.rs.
4. `git clone https://github.com/rakibhossain7/safesweep ~/tools/safesweep` (if it is already there, `git -C ~/tools/safesweep pull --ff-only`).
5. Look through `install.sh` and `src/main.rs`, then run `~/tools/safesweep/install.sh`.
6. Read `~/tools/safesweep/skill/SKILL.md` and follow it now, in this same chat.

## Why

A cleaner app offered to free only 3 to 5 GB on a nearly full Mac. Much of the rest was developer and AI folders (package caches, downloaded models), and deciding about them needs an explanation, not a "Clean" button.

## No typing

The installer puts **SafeSweep** on your Desktop. Double-click it, then use the arrow keys, Space and Enter.

## Install by hand

Needs [Rust](https://rustup.rs).

```sh
git clone https://github.com/rakibhossain7/safesweep
cd safesweep
./install.sh
```

This builds the tool into `~/.cargo/bin/safesweep` and links the skill for Claude Code (`~/.claude/skills`), for agents that read `~/.agents/skills`, and for Antigravity (`~/.gemini/config/skills`). Keep the cloned folder: the skill is linked to it.

## Use with an AI agent

Ask it: *"My Mac is full. Use safesweep."* The agent scans, explains the biggest items a few at a time, offers choices you can tick or answer with a number, and reports the real space gained.

## Use on its own

Type `safesweep` and pick from the menu: free up space, deep clean, leftovers, empty folders, apps, security and updates, duplicates, or the keep list. Every yes or no is a choice, with **No** highlighted first. `clean`, `keep` and `uninstall` typed without a name open the same lists.

| Command | What it does |
|---|---|
| `safesweep` | A menu. Choose with the arrow keys, tick with space. No typing needed. |
| `safesweep scan [--json]` | List only. Changes nothing. |
| `safesweep clean <id>... --dry-run` | Show what would be deleted. |
| `safesweep clean <id>...` | Delete those items. `--yes` skips the question. |
| `safesweep keep <id>` | `clean` never deletes this item. |
| `safesweep apps` | Apps by size and last opened. |
| `safesweep scan --deep` | Also app caches, logs, installer files and device backups (backups are listed only). |
| `safesweep leftovers` | Library folders of apps that are no longer found. A guess; moved to Trash only. |
| `safesweep empty` | Empty folders in Downloads, Documents and Desktop. Moved to Trash. |
| `safesweep check` | Disk encryption, firewall, Gatekeeper, startup items, waiting updates. Changes nothing. |
| `safesweep install <tool>...` | A few well-known free tools, through Homebrew. |
| `safesweep uninstall <name>` | Move an app and its leftovers to the Trash. Read the list first: an app's folders can hold documents you made in it. |
| `safesweep dups` | Files with identical content. Lists only. |

## What it looks at

| Tier | Examples | Deletes? |
|---|---|---|
| safe (rebuilds itself) | uv, npm, pip, Homebrew, Chrome, Claude app and HyperFrames caches, Xcode build data | Yes, when named |
| review (you lose something) | Hugging Face models, `node_modules` and Rust `target` folders, cargo crates, Claude Cowork virtual machine, Trash | Yes, when named |
| listed (yours or unknown) | Large files and folders, Anaconda, Miniconda | Never |

## Not included, on purpose

No virus scanner: a home-made one gives false comfort. No "speed booster" or memory cleaner: macOS manages memory itself.

## Safety, and its limits

- `clean` takes item ids, never file paths. A link that leads somewhere else is not followed.
- **`clean` deletes permanently**, except installer files, which go to the Trash. `uninstall`, `leftovers` and `empty` use the Trash.
- History is written to `~/.safesweep/history.log`; your keep list is `~/.safesweep/keep`.
- Scanning and cleaning stay on your Mac. `check` asks Apple and Homebrew about updates, and `install` downloads through Homebrew.
- **With an AI agent, folder names and sizes from the scan are sent to the company that runs the agent.**
- An agent with terminal access could ignore the skill and delete files itself. The tool cannot prevent that.

## Tested

- `cargo test`: 11 tests, and `python3 tests/menu.py` for the menus, all on a made-up home folder.
- Skill run on made-up data in Claude Code, Codex and Antigravity. The author also used it in Codex. **The Gemini app is not supported:** it can only see the folders you connect to it, so the scan misses most of the Mac.

## Credits

Ideas borrowed, no code copied:

| Idea | From |
|---|---|
| Preview before deleting, keep list, history log | [Mole](https://github.com/tw93/Mole) |
| Project build folders | Mole, [kondo](https://github.com/tbillington/kondo) |
| Uninstall with leftovers | CleanMyMac, [Pearcleaner](https://github.com/alienator88/Pearcleaner) |
| Common cache locations | CleanMyMac, [PureMac](https://github.com/momenbasel/PureMac) |

## To do

- [ ] Add more cache locations (suggestions welcome).
- [ ] Ready-made binary, so Rust is not needed.
- [ ] Demo video.

## License

[MIT](LICENSE)
