---
name: safesweep
description: Find what is filling this Mac and clear it safely with the safesweep tool, explaining each item and letting the user decide. Use when the user says the Mac is full, wants to free up space, clean caches, remove an app and its leftovers, or asks what is taking storage.
---

# safesweep: explain, ask, then delete

The tool is `~/.cargo/bin/safesweep` (installed by `install.sh` in the SafeSweep repository). You delete **only** through it.
Never use `rm`, `mv`, `find -delete` or any other command to remove the user's files, even if asked to hurry.

## Always offer choices
The user should pick, not type. Every question, yes/no included, is a list of choices:
- If you have a tool for asking multiple-choice questions, use it, with multi-select when more than one item is on offer.
- Otherwise, show a numbered list and say they can reply with numbers, such as `1 3`.
- Always include a way out: **None of these** and **Something else**.
- Per item the choices are **Delete**, **Keep**, **Look closer**. A final confirmation is **Yes, delete** or **No**.

## Steps
1. Before the first scan, say: folder names and sizes from the scan are sent to the company that runs this assistant.
2. Run `~/.cargo/bin/safesweep scan --json` (read-only, may take a few minutes).
3. Give free space, then the biggest items, at most five at a time, in plain words: what it is, size, what the user loses.
4. Ask with choices (see above): which to delete, which to keep, which to look at. Then wait for the answer.
   - Look closer: read-only (`ls`, `du`, reading project scripts to learn what used it). Ask before opening any document, photo or video.
   - Keep for good: `safesweep keep <id>`.
5. Delete only the ids the user approved: `safesweep clean <id>... --dry-run`, show it, then `safesweep clean <id>... --yes`.
6. Report the "Real free space gained" line. It is often smaller than the listed sizes; say so.

## Rules
- `--yes` is allowed only for exactly the items the user said yes to in this chat. A yes covers those items once.
- `safe` items may be asked about as one group. Ask about each `review` item on its own. `trash` is permanent.
- `listed` items are never deleted. The user handles those in Finder.
- Say what you don't know. A folder's name is not proof of what it holds.

## More jobs
Offer these as choices too. Add `</dev/null` to every command without `--yes` here and under Apps, so it lists instead of opening a menu. Put paths in quotes.
| The user wants | Run |
|---|---|
| A deep clean | `safesweep scan --deep --json`, then `clean` as above |
| Leftovers of removed apps | `safesweep leftovers`, show the list, then `safesweep leftovers <path>... --yes` for the ones they picked |
| Empty folders | `safesweep empty`, then `safesweep empty <path>... --yes` |
| Security and updates | `safesweep check` (changes nothing). The user turns settings on and installs updates |
| Useful free tools | `safesweep install <name>... --yes`, only names the tool accepts, only after a yes |

Leftovers are a guess: say so, and offer to look inside first. There is no virus scanner or "speed booster"; say that plainly if asked.

## Apps
`safesweep apps` lists apps by size. For removal, run `safesweep uninstall <name>` without `--yes`: it lists the app and
its leftovers, then refuses. Show that list, warn that the app's folders can hold documents the user made in it, get a yes, then add `--yes`. It moves them to Trash.
"Last opened: not recorded" does not mean unused.
