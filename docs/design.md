# safesweep: design

"SafeSweep": clears what is known to be safe, asks about the rest.

## Why
Pure Mac reported 3 to 5 GB to clean. Much of the large space was in developer and AI folders, and deciding about them needed an explanation of what each was and what deleting it loses.

## Goals
- A Rust command-line tool that finds that space and deletes it safely.
- A skill for Claude Code, Codex, Gemini CLI and Antigravity that explains each item, asks, and acts on the answer.
- Report the real free space gained, not just folder sizes.

## Not doing (first version)
Window app, scheduled or automatic cleaning, duplicate finder, app uninstaller, anything needing `sudo`, Windows or Linux.

A failure even if it works: it deletes something the user wanted.

## Approaches
| Option | Trade-off |
|---|---|
| A. Skill only | Quickest; safety depends on each agent |
| **B. Rust tool + skill (chosen)** | More work; one set of deletion rules for every agent |
| C. Skill first, tool later | Early results; scan work done twice |

## The tool
| Command | What it does |
|---|---|
| `safesweep` | Arrow-key checklist. Nothing pre-ticked outside "safe". Asks before deleting. |
| `safesweep scan [--json]` | Lists items. Changes nothing. |
| `safesweep clean <id>...` | Deletes those items. Asks first; `--yes` skips the question (for agents, after the user said yes). |

Each item has: id, name, size, tier, why it is there, what you lose, last changed date.

| Tier | Can `safesweep` delete it? |
|---|---|
| Safe (rebuilds itself) | Yes |
| Download again (you lose a feature until then) | Yes, only when named or ticked |
| Yours, and anything unrecognised | No. Listed only |

## Items in the first version
| Item | Tier | How |
|---|---|---|
| `uv` cache, default and per-app | Safe | `uv cache clean` |
| npm download cache (`_cacache` only, not `_npx`) | Safe | delete |
| Chrome cache (not the profile) | Safe | delete |
| Claude app cache and old update files | Safe | delete; skip files in use |
| HyperFrames browser and models (not `history`) | Safe | delete |
| Hugging Face models, one item each | Download again | see below |
| Claude Cowork virtual machine | Download again | refuse if in use |
| Anaconda and Miniconda | Listed only | |
| Large folders in Downloads, Application Support, `.cache`, `tools` | Listed only | |

**Hugging Face models.** The real files may sit in a shared `hub/blobs` folder, linked from the model's folder. Delete only files that no other model or dataset links to, then the model's folder. A re-run after an interruption must finish the job. Files no model links to are listed only.

## Safety rules (in the tool)
- `clean` accepts item ids only, never file paths.
- Every delete target must resolve to somewhere inside that item's own folder (or `hub/blobs` for models). Links leading elsewhere are not followed.
- An item that fails is reported; the others still run.
- No network use.

## The skill
Stored in `~/.claude/skills/safesweep`, linked into `~/.agents/skills` and `~/.gemini/config/skills`.

1. Run `safesweep scan --json`.
2. Explain the biggest items in plain words, a few at a time.
3. Ask: delete, keep, or look closer. Looking closer is read-only, and the agent asks before opening any document.
4. Delete only through `safesweep clean`, only the items the user approved.
5. Report the real space gained.

With Codex or Gemini, folder names and sizes are sent to that company. The skill says so before the first scan.

The limit: an agent with Terminal access could ignore the skill and delete files itself. The tool cannot prevent that.

## How we know it works
- Tests on a made-up home folder: scan changes nothing; "yours" items cannot be deleted; a link pointing outside is not followed; a shared model file survives.
- One real `safesweep scan`, compared with `du`.
- One skill run each in Claude Code, Codex and Antigravity. Gemini CLI is untested.

## Left to the builder
Crates, code layout, wording of the explanations, the size below which folders are not listed.

## Added after research (CleanMyMac, Mole, PureMac, Pearcleaner)
This section replaces anything above that disagrees with it.

| Feature | Idea from | In safesweep |
|---|---|---|
| Preview before deleting | Mole | `safesweep clean <id>... --dry-run` |
| Project build folders (`node_modules`, Rust `target`) | Mole, kondo | Review tier, only beside `package.json` / `Cargo.toml` |
| App uninstall with leftovers | CleanMyMac, Pearcleaner | `safesweep apps`, `safesweep uninstall <name>`: moves to Trash; leftovers matched by exact bundle id only |
| Big files overview | CleanMyMac | Listed only, never deleted |
| Trash, Xcode, Homebrew, pip, cargo caches | CleanMyMac, PureMac | Items |
| Keep list and history log | Mole | `safesweep keep <id>`, `~/.safesweep/history.log` |

Tiers are `safe`, `review` (deletable when named; you lose something) and `listed`.
No outside crates: the picker is an arrow-key checklist. `safesweep dups` lists identical files.
Still out: malware scan, speed "optimisation", app updater, schedule, window app.
