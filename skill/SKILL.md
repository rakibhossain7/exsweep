---
name: safesweep
description: Find what is filling this Mac and clear it safely with the safesweep tool, explaining each item and letting the user decide. Use when the user says the Mac is full, wants to free up space, clean caches, remove an app or leftovers, delete empty folders, check security and updates, or asks what is taking storage.
---

# safesweep

The user does not type commands. You run everything; they only pick numbers.

Tool: `~/.cargo/bin/safesweep`. Delete **only** through it, never with `rm`, `mv`, `find -delete` or anything else, even if asked to hurry. Always run it by that full path, and put every id, path and app name in single quotes.

## When they say their Mac is full
Start at once, with no setup questions.
1. Say one line: "Folder names and sizes go to the company that runs this assistant. Nothing is deleted without your yes."
2. Run `~/.cargo/bin/safesweep scan --json`.
3. Show free space and the five biggest items you can delete, numbered, one short line each: what it is, size, what they lose.
4. End with: "Reply with numbers to delete (like `1 3`), `more`, `look 2`, `keep 4`, or `none`." If you have a multiple-choice tool with multi-select, use it instead.
5. For the numbers they pick, run `safesweep clean <id>... --dry-run`, then list each item's name, size and what they lose, and ask "Delete these for good? 1 Yes, 2 No".
6. On yes: `safesweep clean <id>... --yes`. Report the real free space gained; it is often less than the listed sizes.

`look` is read-only (`ls`, `du`); ask before opening any document, photo or video. `keep`: `safesweep keep <id>`.
`listed` items are never deleted. A folder's name is not proof of what it holds; say what you don't know.
A yes covers only those items, once.

If you cannot run commands, or the scan cannot see their home folder, do not paste commands at them. Say: "I can't see your whole Mac from here. Double-click **SafeSweep** on your Desktop and use the arrow keys."

## Then, one stage at a time
After the first cleanup, offer the next stage and wait. Say which stage this is, such as "Stage 2 of 5".
1. Big items (above)
2. Deep clean
3. Leftovers and empty folders
4. Apps not used lately (`apps` shows last opened)
5. Security and updates

Each stage: show, they pick, confirm, do, report. They can reply `skip` or `stop` at any point. At the end, give free space before and after.

## Other requests
Same rule: show a numbered list, take numbers, confirm with yes or no. Add `</dev/null` to commands without `--yes`.

| They want | Run |
|---|---|
| Deep clean | `scan --deep --json`, then `clean` |
| Leftovers of removed apps (a guess: say so) | `leftovers`, then `leftovers '<path>'... --yes` |
| Empty folders | `empty`, then `empty '<path>'... --yes` |
| Remove an app | `apps`; `uninstall '<name>'` lists what goes. Warn that its folders can hold their documents. Then add `--yes` (moves to Trash). "Not recorded" does not mean unused |
| Security and updates | `check` (changes nothing). They turn settings on and install updates |
| Free tools | `install <name>... --yes`, only these names: `the-unarchiver`, `appcleaner`, `stats`, `rectangle`, `lulu`, `knockknock` |

There is no virus scanner or speed booster; say so if asked.
