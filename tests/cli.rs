// Every test runs against a made-up home folder. Nothing real is touched.
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;

fn home(name: &str) -> PathBuf {
    let h = std::env::temp_dir().join(format!("safesweep-test-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&h);
    fs::create_dir_all(&h).unwrap();
    h.canonicalize().unwrap()
}

fn put(p: &Path) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, vec![b'x'; 8192]).unwrap();
}

fn run(h: &Path, args: &[&str]) -> (bool, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_safesweep"))
        .args(args)
        .env("SAFESWEEP_HOME", h)
        .env("SAFESWEEP_APPS", h.join("Applications"))
        .env("PATH", "/usr/bin:/bin") // no real uv in tests
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    (o.status.success(), text)
}

#[test]
fn scan_lists_and_changes_nothing() {
    let h = home("scan");
    put(&h.join(".cache/uv/a"));
    put(&h.join("Downloads/proj/node_modules/x/y"));
    put(&h.join("Downloads/proj/package.json"));
    put(&h.join("Downloads/loose/node_modules/y")); // no package.json
    let (ok, out) = run(&h, &["scan", "--json"]);
    assert!(ok, "{out}");
    assert!(out.contains("\"id\":\"uv\""), "{out}");
    assert!(out.contains("project:Downloads/proj/node_modules"), "{out}");
    assert!(!out.contains("project:Downloads/loose"), "{out}");
    assert!(h.join(".cache/uv/a").exists());
}

#[test]
fn clean_needs_yes_and_honours_dry_run_and_keep() {
    let h = home("clean");
    let f = h.join(".npm/_cacache/a");
    put(&f);
    put(&h.join(".npm/_npx/keep"));
    assert!(!run(&h, &["clean", "npm"]).0); // no terminal, no --yes
    assert!(run(&h, &["clean", "npm", "--dry-run"]).0);
    assert!(f.exists());
    assert!(run(&h, &["keep", "npm"]).0);
    assert!(!run(&h, &["clean", "npm", "--yes"]).0);
    assert!(f.exists());
    fs::remove_file(h.join(".safesweep/keep")).unwrap();
    let (ok, out) = run(&h, &["clean", "npm", "--yes"]);
    assert!(ok, "{out}");
    assert!(!f.exists() && h.join(".npm/_npx/keep").exists());
    assert!(fs::read_to_string(h.join(".safesweep/history.log")).unwrap().contains("npm"));
}

#[test]
fn refuses_paths_listed_items_and_links_leading_elsewhere() {
    let h = home("safety");
    let mine = h.join("Documents/mine/a");
    put(&mine);
    assert!(!run(&h, &["clean", "Documents/mine", "--yes"]).0);
    assert!(!run(&h, &["clean", "../..", "--yes"]).0);
    fs::create_dir_all(h.join(".npm")).unwrap();
    symlink(h.join("Documents/mine"), h.join(".npm/_cacache")).unwrap();
    let _ = run(&h, &["clean", "npm", "--yes"]);
    assert!(mine.exists());
}

#[test]
fn model_delete_keeps_shared_blobs() {
    let h = home("hf");
    let hub = h.join(".cache/huggingface/hub");
    for b in ["only", "shared"] {
        put(&hub.join("blobs").join(b));
    }
    for (m, blobs) in [("models--a--one", vec!["only", "shared"]), ("models--b--two", vec!["shared"])] {
        let snap = hub.join(m).join("snapshots/r1");
        fs::create_dir_all(&snap).unwrap();
        for b in blobs {
            symlink(hub.join("blobs").join(b), snap.join(b)).unwrap();
        }
    }
    let (ok, out) = run(&h, &["clean", "hf:a/one", "--yes"]);
    assert!(ok, "{out}");
    assert!(!hub.join("models--a--one").exists());
    assert!(!hub.join("blobs/only").exists());
    assert!(hub.join("blobs/shared").exists());
}

#[test]
fn uninstall_moves_app_and_exact_leftovers_to_trash() {
    let h = home("apps");
    let plist = h.join("Applications/Demo.app/Contents/Info.plist");
    fs::create_dir_all(plist.parent().unwrap()).unwrap();
    fs::write(&plist, "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.example.demo</string></dict></plist>").unwrap();
    put(&h.join("Library/Caches/com.example.demo/a"));
    put(&h.join("Library/Caches/com.example.demo2/a"));
    assert!(!run(&h, &["uninstall", "Demo"]).0);
    let (ok, out) = run(&h, &["uninstall", "Demo", "--yes"]);
    assert!(ok, "{out}");
    assert!(!h.join("Applications/Demo.app").exists());
    assert!(!h.join("Library/Caches/com.example.demo").exists());
    assert!(h.join("Library/Caches/com.example.demo2").exists());
    assert!(h.join(".Trash").read_dir().unwrap().count() >= 2);
}

#[test]
fn dups_lists_identical_files_only() {
    let h = home("dups");
    for (name, byte) in [("a", 1u8), ("b", 1), ("c", 2)] {
        let p = h.join("Downloads").join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![byte; 10_000_001]).unwrap();
    }
    let (ok, out) = run(&h, &["dups"]);
    assert!(ok, "{out}");
    assert!(out.contains("2 copies") && out.contains("Downloads/b") && !out.contains("Downloads/c"), "{out}");
    assert!(h.join("Downloads/b").exists());
}

#[test]
fn dry_run_covers_uninstall() {
    let h = home("dry");
    fs::create_dir_all(h.join("Applications/Demo.app/Contents")).unwrap();
    let (ok, out) = run(&h, &["uninstall", "Demo", "--yes", "--dry-run"]);
    assert!(ok, "{out}");
    assert!(h.join("Applications/Demo.app").exists());
}

#[test]
fn only_cargo_targets_and_known_keep_ids() {
    let h = home("target");
    for p in ["real", "source"] {
        put(&h.join("Projects").join(p).join("Cargo.toml"));
        put(&h.join("Projects").join(p).join("target/a"));
    }
    put(&h.join("Projects/real/target/CACHEDIR.TAG"));
    let (_, out) = run(&h, &["scan", "--json"]);
    assert!(out.contains("project:Projects/real/target") && !out.contains("project:Projects/source/target"), "{out}");
    assert!(!run(&h, &["keep", "typo"]).0);
    assert!(run(&h, &["keep", "project:Projects/real/target"]).0);
}

#[test]
fn leftovers_and_empty_folders_go_to_trash_and_only_from_the_list() {
    let h = home("tidy");
    let plist = h.join("Applications/Demo.app/Contents/Info.plist");
    fs::create_dir_all(plist.parent().unwrap()).unwrap();
    fs::write(&plist, "<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>com.example.demo</string></dict></plist>").unwrap();
    put(&h.join("Library/Caches/com.gone.old/a"));
    put(&h.join("Library/Caches/com.example.helper/a")); // same maker as an installed app
    put(&h.join("Documents/mine/a"));
    fs::create_dir_all(h.join("Documents/nothing")).unwrap();
    let (_, out) = run(&h, &["leftovers"]);
    assert!(out.contains("com.gone.old") && !out.contains("com.example.helper"), "{out}");
    let mine = h.join("Documents/mine");
    assert!(!run(&h, &["empty", mine.to_str().unwrap(), "--yes"]).0);
    let gone = h.join("Library/Caches/com.gone.old");
    let empty = h.join("Documents/nothing");
    assert!(!run(&h, &["leftovers", gone.to_str().unwrap()]).0); // no --yes
    assert!(run(&h, &["leftovers", gone.to_str().unwrap(), "--yes"]).0);
    assert!(run(&h, &["empty", empty.to_str().unwrap(), "--yes"]).0);
    assert!(mine.exists() && !gone.exists() && !empty.exists());
    assert_eq!(h.join(".Trash").read_dir().unwrap().count(), 2);
}

#[test]
fn deep_items_and_tool_list() {
    let h = home("deep");
    put(&h.join("Downloads/setup.dmg"));
    let (_, plain) = run(&h, &["scan", "--json"]);
    let (_, deep) = run(&h, &["scan", "--deep", "--json"]);
    assert!(!plain.contains("installer:") && deep.contains("installer:Downloads/setup.dmg"), "{deep}");
    assert!(run(&h, &["clean", "installer:Downloads/setup.dmg", "--yes"]).0);
    assert!(!h.join("Downloads/setup.dmg").exists() && h.join(".Trash").read_dir().unwrap().count() == 1);
    assert!(!run(&h, &["install", "something-else", "--yes"]).0);
}

#[test]
fn emptying_trash_never_takes_what_this_run_moves_there() {
    let h = home("order");
    put(&h.join("Downloads/setup.dmg"));
    put(&h.join(".Trash/old"));
    assert!(run(&h, &["clean", "installer:Downloads/setup.dmg", "trash", "--yes"]).0);
    assert!(!h.join(".Trash/old").exists());
    assert_eq!(h.join(".Trash").read_dir().unwrap().count(), 1);
}
