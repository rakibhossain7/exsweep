#!/usr/bin/env python3
"""Drive the menus in a real terminal on a made-up home. Run: cargo build && python3 tests/menu.py"""
import os, pty, select, shutil, tempfile, time

BIN = os.path.join(os.path.dirname(__file__), "..", "target", "debug", "safesweep")
UP, DOWN, ENTER, SPACE = b"\x1b[A", b"\x1b[B", b"\r", b" "

def run(args, keys):
    home = os.path.realpath(tempfile.mkdtemp())
    os.makedirs(f"{home}/.npm/_cacache"); open(f"{home}/.npm/_cacache/a", "wb").write(b"x" * 8192)
    os.makedirs(f"{home}/Applications")
    pid, fd = pty.fork()
    if pid == 0:
        os.execve(BIN, [BIN, *args], {"SAFESWEEP_HOME": home, "SAFESWEEP_APPS": f"{home}/Applications", "PATH": "/usr/bin:/bin"})
    out = b""
    def read(t):
        nonlocal out
        end = time.time() + t
        while time.time() < end:
            if select.select([fd], [], [], .05)[0]:
                try: out += os.read(fd, 4096)
                except OSError: return
    read(.6)
    for k in keys:
        os.write(fd, k); read(.3)
    os.kill(pid, 9); os.waitpid(pid, 0)
    kept = f"{home}/.safesweep/keep"
    r = (os.path.exists(f"{home}/.npm/_cacache/a"), open(kept).read() if os.path.exists(kept) else "", out.decode(errors="replace"))
    shutil.rmtree(home)
    return r

# menu > free up > tick > enter > "Delete them permanently"
there, _, out = run([], [ENTER, SPACE, ENTER, DOWN, ENTER])
assert not there and "Real free space gained" in out, out
# enter twice on the action question: the highlighted row is "Nothing, go back"
assert run([], [ENTER, SPACE, ENTER, ENTER])[0]
# "Keep them for good"
there, kept, _ = run([], [ENTER, SPACE, ENTER, DOWN, DOWN, ENTER])
assert there and "npm" in kept
# dry run deletes nothing
there, _, out = run(["--dry-run"], [ENTER, SPACE, ENTER, DOWN, ENTER])
assert there and "Dry run" in out, out
# typed command: yes/no is a menu, No first
assert run(["clean", "npm"], [ENTER])[0]
assert not run(["clean", "npm"], [DOWN, ENTER])[0]
# the menu has every section, and Deep clean runs
out = run([], [DOWN, ENTER, b"q"])[2]
assert all(w in out for w in ["Deep clean", "Leftovers", "Empty folders", "Apps", "Security"]), out
assert "Tick what you want" in out, out
# q leaves without touching anything
assert run(["clean"], [SPACE, b"q"])[0]
print("menu checks passed")
