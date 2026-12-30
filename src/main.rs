//! safesweep: find what is filling this Mac, explain it, delete only known items.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{self, IsTerminal, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq)]
enum Tier {
    Safe,
    Review,
    Listed,
}

enum How {
    Remove,
    Uv,
    Model { hub: PathBuf },
    Cache, // an app's cache: not while the app has it open
    Trash, // a file of yours that can be put back
    Never,
}

struct Item {
    id: String,
    name: String,
    tier: Tier,
    path: PathBuf, // relative to home
    size: u64,
    why: &'static str,
    lose: &'static str,
    how: How,
}

fn home() -> PathBuf {
    let h = std::env::var_os("SAFESWEEP_HOME").or_else(|| std::env::var_os("HOME")).expect("HOME not set");
    fs::canonicalize(h).expect("home folder not found")
}

fn apps_dir() -> PathBuf {
    std::env::var_os("SAFESWEEP_APPS").map(PathBuf::from).unwrap_or_else(|| "/Applications".into())
}

/// Disk blocks used, without following links; hard links counted once.
fn size_of(p: &Path, seen: &mut HashSet<(u64, u64)>) -> u64 {
    let Ok(m) = fs::symlink_metadata(p) else { return 0 };
    if m.nlink() > 1 && !m.is_dir() && !seen.insert((m.dev(), m.ino())) {
        return 0;
    }
    let mut total = m.blocks() * 512;
    if m.is_dir() {
        for e in fs::read_dir(p).into_iter().flatten().flatten() {
            total += size_of(&e.path(), seen);
        }
    }
    total
}

fn du(p: &Path) -> u64 {
    size_of(p, &mut HashSet::new())
}

fn children(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
    v.sort();
    v
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// True only if the path is exactly where it claims to be: inside home, no link on the way.
fn is_real(home: &Path, rel: &Path) -> bool {
    fs::canonicalize(home.join(rel)).map(|c| c == home.join(rel)).unwrap_or(false)
}

fn item(id: &str, name: &str, tier: Tier, path: &str, why: &'static str, lose: &'static str, how: How) -> Item {
    Item { id: id.into(), name: name.into(), tier, path: path.into(), size: 0, why, lose, how }
}

/// Real folders directly holding links, at any depth.
fn link_targets(dir: &Path, out: &mut HashSet<PathBuf>) {
    for p in children(dir) {
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.is_dir() {
            link_targets(&p, out);
        } else if m.is_symlink() {
            if let Ok(t) = fs::canonicalize(&p) {
                out.insert(t);
            }
        }
    }
}

/// Files in hub/blobs that only this repo links to.
fn own_blobs(hub: &Path, repo: &Path) -> Vec<PathBuf> {
    let mut mine = HashSet::new();
    link_targets(repo, &mut mine);
    let mut others = HashSet::new();
    for p in children(hub) {
        if p != repo && file_name(&p) != "blobs" {
            link_targets(&p, &mut others);
        }
    }
    let blobs = hub.join("blobs");
    mine.into_iter().filter(|t| t.starts_with(&blobs) && !others.contains(t)).collect()
}

/// node_modules beside package.json, target beside Cargo.toml.
fn project_junk(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    for p in children(dir) {
        if !fs::symlink_metadata(&p).map(|m| m.is_dir()).unwrap_or(false) {
            continue;
        }
        let n = file_name(&p);
        let junk = (n == "node_modules" && dir.join("package.json").is_file())
            || (n == "target" && dir.join("Cargo.toml").is_file() && p.join("CACHEDIR.TAG").is_file());
        if junk {
            out.push(p);
        } else if depth > 0 && !n.starts_with('.') && n != "node_modules" && !n.ends_with(".app") {
            project_junk(&p, depth - 1, out);
        }
    }
}

fn big_files(dir: &Path, depth: u8, out: &mut Vec<(PathBuf, u64)>) {
    for p in children(dir) {
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.is_file() && m.blocks() * 512 >= 500_000_000 {
            out.push((p, m.blocks() * 512));
        } else if m.is_dir() && depth > 0 && file_name(&p) != "node_modules" {
            big_files(&p, depth - 1, out);
        }
    }
}

fn scan(home: &Path, deep: bool) -> Vec<Item> {
    use How::*;
    use Tier::*;
    let rel = |p: &Path| p.strip_prefix(home).unwrap_or(p).to_string_lossy().into_owned();
    let mut v = Vec::new();
    let support = home.join("Library/Application Support");

    let again = "Downloads again when next needed";
    v.push(item("uv", "uv package cache", Safe, ".cache/uv", "Python packages uv downloaded", again, Uv));
    for app in children(&support) {
        if app.join("uv/cache").is_dir() {
            let n = file_name(&app);
            v.push(item(&format!("uv:{n}"), &format!("{n} uv cache"), Safe, &rel(&app.join("uv/cache")), "Python packages this app downloaded", again, Uv));
        }
    }
    for (id, name, path, why) in [
        ("npm", "npm download cache", ".npm/_cacache", "Packages npm downloaded"),
        ("pip", "pip cache", "Library/Caches/pip", "Packages pip downloaded"),
        ("homebrew", "Homebrew downloads", "Library/Caches/Homebrew", "Installers Homebrew downloaded"),
        ("chrome", "Chrome cache", "Library/Caches/Google/Chrome", "Saved web page files, not your profile"),
        ("claude-cache", "Claude app cache", "Library/Application Support/Claude/Cache/Cache_Data", "Saved web files"),
        ("claude-cache2", "Claude app cache 2", "Library/Application Support/Claude/Cache.noindex/Cache_Data", "Saved web files"),
        ("claude-update", "Claude old update files", "Library/Caches/com.anthropic.claudefordesktop.ShipIt", "Left over from updates"),
        ("hyperframes-browser", "HyperFrames browser", ".cache/hyperframes/chrome", "Browser used to render video"),
        ("hyperframes-whisper", "HyperFrames speech-to-text models", ".cache/hyperframes/whisper", "Used for captions"),
        ("hyperframes-tts", "HyperFrames voice models", ".cache/hyperframes/tts", "Used for voice-over"),
        ("xcode-derived", "Xcode build data", "Library/Developer/Xcode/DerivedData", "Rebuilt by Xcode"),
    ] {
        let lose = if id == "xcode-derived" { "Xcode rebuilds it on the next build" } else { again };
        v.push(item(id, name, Safe, path, why, lose, Remove));
    }
    v.push(item("cargo-cache", "Rust downloaded crates", Review, ".cargo/registry/cache", "Libraries cargo downloaded", "Offline Rust builds until downloaded again", Remove));
    v.push(item("cowork-vm", "Claude Cowork virtual machine", Review, "Library/Application Support/Claude/vm_bundles", "Runs Cowork tasks", "Anything saved only inside it; Cowork downloads it again", Remove));

    let mut hubs = vec![home.join(".cache/huggingface/hub")];
    hubs.extend(children(&support).into_iter().map(|a| a.join("huggingface/hub")));
    for hub in hubs.iter().filter(|h| h.is_dir()) {
        let owner = hub.strip_prefix(&support).ok().and_then(|p| p.iter().next()).map(|a| format!("{}:", a.to_string_lossy()));
        for repo in children(hub) {
            let Some(n) = file_name(&repo).strip_prefix("models--").map(|n| n.replace("--", "/")) else { continue };
            let id = format!("hf:{}{n}", owner.clone().unwrap_or_default());
            v.push(item(&id, &format!("AI model {n}"), Review, &rel(&repo), "A model some tool downloaded from Hugging Face", "That tool stops working until it downloads again", Model { hub: hub.clone() }));
        }
    }

    let mut junk = Vec::new();
    for top in ["Downloads", "Documents", "Desktop", "Projects", "Developer"] {
        project_junk(&home.join(top), 4, &mut junk);
    }
    for p in junk {
        let r = rel(&p);
        v.push(item(&format!("project:{r}"), &r, Review, &r, "Packages or build output of a project", "The project needs install or build again", Remove));
    }
    v.push(item("trash", "Trash", Review, ".Trash", "Files you already threw away", "Those files, permanently", Remove));

    for (name, p) in [("Anaconda", "/opt/anaconda3"), ("Miniconda", "/opt/miniconda3")] {
        if std::env::var_os("SAFESWEEP_HOME").is_none() && Path::new(p).is_dir() {
            v.push(item(&name.to_lowercase(), name, Listed, p, "A Python install", "Your Python and its packages", Never));
        }
    }
    let mut files = Vec::new();
    for top in ["Downloads", "Documents", "Desktop", "Movies"] {
        big_files(&home.join(top), 5, &mut files);
    }
    for (p, _) in files {
        let r = rel(&p);
        v.push(item(&format!("file:{r}"), &r, Listed, &r, "A large file of yours", "Your own file", Never));
    }
    for top in ["Downloads", "Library/Application Support", ".cache", "tools"] {
        for p in children(&home.join(top)) {
            if p.is_dir() {
                let r = rel(&p);
                v.push(item(&format!("folder:{r}"), &r, Listed, &r, "A large folder; check before touching", "Unknown to safesweep", Never));
            }
        }
    }

    if deep {
        deep_items(home, &mut v);
    }

    for i in &mut v {
        // join keeps absolute paths (conda) as they are
        let p = home.join(&i.path);
        if let Model { hub } = &i.how {
            let mut seen = HashSet::new();
            i.size = size_of(&p, &mut seen) + own_blobs(hub, &p).iter().map(|b| size_of(b, &mut seen)).sum::<u64>();
        } else if p.exists() && (matches!(i.how, Never) || is_real(home, &i.path)) {
            i.size = du(&p);
        }
    }
    let inside: Vec<(PathBuf, u64)> =
        v.iter().filter(|i| !i.id.starts_with("folder:")).map(|i| (i.path.clone(), i.size)).collect();
    for i in v.iter_mut().filter(|i| i.id.starts_with("folder:")) {
        let listed: u64 = inside.iter().filter(|(p, _)| p.starts_with(&i.path)).map(|(_, n)| n).sum();
        if listed > 0 {
            i.size = i.size.saturating_sub(listed);
            i.name = format!("{} (everything else in it)", i.name);
        }
    }
    v.retain(|i| {
        i.size > if i.id.starts_with("folder:") {
            500_000_000
        } else if i.id.starts_with("appcache:") {
            100_000_000
        } else {
            0
        }
    });
    v.sort_by_key(|i| (i.tier as u8, std::cmp::Reverse(i.size)));
    v
}

fn deep_items(home: &Path, v: &mut Vec<Item>) {
    use Tier::*;
    let rel = |p: &Path| p.strip_prefix(home).unwrap_or(p).to_string_lossy().into_owned();
    for c in children(&home.join("Library/Caches")) {
        let n = file_name(&c);
        let system = n.starts_with("com.apple") || ["CloudKit", "FamilyCircle", "GeoServices", "PassKit", "JetBrains"].contains(&n.as_str());
        let r = PathBuf::from(rel(&c));
        // skip what another item already covers
        if system || !c.is_dir() || v.iter().any(|i| i.path.starts_with(&r)) {
            continue;
        }
        v.push(item(&format!("appcache:{n}"), &format!("{n} cache"), Review, &rel(&c), "Files an app saved to work faster", "Usually rebuilt, though some apps keep history here. Quit the app first", How::Cache));
    }
    v.push(item("logs", "Old log files", Review, "Library/Logs", "Diagnostic notes apps wrote", "History you might want when reporting a problem", How::Remove));
    let mut files = Vec::new();
    for top in ["Downloads", "Desktop"] {
        installers(&home.join(top), 2, &mut files);
    }
    for p in files {
        let r = rel(&p);
        v.push(item(&format!("installer:{r}"), &r, Review, &r, "An installer file, often no longer needed once installed", "Nothing yet: it moves to the Trash", How::Trash));
    }
    for p in children(&home.join("Library/Application Support/MobileSync/Backup")) {
        let r = rel(&p);
        v.push(item(&format!("backup:{}", file_name(&p)), "iPhone or iPad backup", Listed, &r, "A device backup on this Mac", "The backup", How::Never));
    }
}

fn installers(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    for p in children(dir) {
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.is_file() && p.extension().is_some_and(|e| ["dmg", "pkg", "iso", "xip"].iter().any(|x| e.eq_ignore_ascii_case(x))) {
            out.push(p);
        } else if m.is_dir() && depth > 0 && p.extension().is_none() {
            installers(&p, depth - 1, out);
        }
    }
}

fn human(b: u64) -> String {
    if b >= 1_000_000_000 {
        format!("{:.1} GB", b as f64 / 1e9)
    } else if b >= 1_000_000 {
        format!("{:.0} MB", b as f64 / 1e6)
    } else {
        format!("{} KB", b / 1000)
    }
}

fn free_bytes(p: &Path) -> Option<u64> {
    let o = Command::new("df").arg("-k").arg(p).output().ok()?;
    let line = String::from_utf8_lossy(&o.stdout).lines().nth(1)?.to_string();
    line.split_whitespace().nth(3)?.parse::<u64>().ok().map(|k| k * 1024)
}

fn changed_days(p: &Path) -> Option<u64> {
    let t = fs::metadata(p).ok()?.modified().ok()?;
    Some(SystemTime::now().duration_since(t).ok()?.as_secs() / 86400)
}

fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 32 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out + "\""
}

fn tier_name(t: Tier) -> &'static str {
    match t {
        Tier::Safe => "safe",
        Tier::Review => "review",
        Tier::Listed => "listed",
    }
}

fn print_items(home: &Path, items: &[Item], as_json: bool) {
    let free = free_bytes(home).unwrap_or(0);
    if as_json {
        let rows: Vec<String> = items
            .iter()
            .map(|i| {
                format!(
                    "{{\"id\":{},\"name\":{},\"tier\":\"{}\",\"bytes\":{},\"size\":\"{}\",\"why\":{},\"lose\":{},\"path\":{},\"changed_days_ago\":{}}}",
                    json(&i.id), json(&i.name), tier_name(i.tier), i.size, human(i.size), json(i.why), json(i.lose),
                    json(&home.join(&i.path).to_string_lossy()),
                    changed_days(&home.join(&i.path)).map_or("null".into(), |d| d.to_string())
                )
            })
            .collect();
        println!("{{\"free_bytes\":{free},\"items\":[{}]}}", rows.join(","));
        return;
    }
    println!("Free: {}", human(free));
    let mut last = None;
    let shown = items.iter().filter(|i| i.tier != Tier::Listed).count() + 15;
    for (n, i) in items.iter().enumerate().take(shown) {
        if last != Some(i.tier as u8) {
            last = Some(i.tier as u8);
            println!("\n{}", match i.tier {
                Tier::Safe => "SAFE TO CLEAR (rebuilds itself)",
                Tier::Review => "REVIEW FIRST (you lose something)",
                Tier::Listed => "YOURS OR UNKNOWN (shown only)",
            });
        }
        println!("{:>3}  {:>9}  {}\n                id: {}  |  lose: {}", n + 1, human(i.size), i.name, i.id, i.lose);
    }
    if items.len() > shown {
        println!("     ... {} smaller listed items (see --json)", items.len() - shown);
    }
}

fn state_file(home: &Path, name: &str) -> PathBuf {
    home.join(".safesweep").join(name)
}

fn kept(home: &Path) -> HashSet<String> {
    fs::read_to_string(state_file(home, "keep")).unwrap_or_default().lines().map(String::from).collect()
}

fn append(home: &Path, name: &str, line: &str) -> io::Result<()> {
    fs::create_dir_all(home.join(".safesweep"))?;
    writeln!(fs::OpenOptions::new().create(true).append(true).open(state_file(home, name))?, "{line}")
}

fn confirm(yes: bool, question: &str, details: &str, yes_label: &str) -> Result<(), String> {
    if yes {
        return Ok(());
    }
    if !io::stdin().is_terminal() {
        return Err("not deleting: no terminal to ask in. Add --yes only after the user agreed.".into());
    }
    match choose(&format!("{details}\n{question}"), &["No, cancel", yes_label])? {
        Some(1) => Ok(()),
        _ => Err("cancelled, nothing deleted".into()),
    }
}

/// Is any file under this folder open in some program?
fn in_use(p: &Path) -> bool {
    Command::new("/usr/sbin/lsof").arg("-t").arg("+D").arg(p).output().map(|o| !o.stdout.is_empty()).unwrap_or(true)
}

fn delete(home: &Path, i: &Item) -> Result<(), String> {
    if !is_real(home, &i.path) {
        return Err("skipped: a link leads somewhere else".into());
    }
    let p = home.join(&i.path);
    let err = |e: io::Error| e.to_string();
    match &i.how {
        How::Never => Err("this is listed only".into()),
        How::Uv => {
            // uv waits for its own lock, so prefer it when installed
            match Command::new("uv").args(["cache", "clean"]).env("UV_CACHE_DIR", &p).status() {
                Ok(s) if s.success() => Ok(()),
                Ok(_) => Err("uv cache clean failed".into()),
                Err(_) => fs::remove_dir_all(&p).map_err(err),
            }
        }
        How::Model { hub } => {
            if !is_real(home, hub.strip_prefix(home).map_err(|e| e.to_string())?) {
                return Err("skipped: the model folder is a link".into());
            }
            // blobs first: if interrupted, the model is still listed and a re-run finishes
            for b in own_blobs(hub, &p) {
                fs::remove_file(b).map_err(err)?;
            }
            fs::remove_dir_all(&p).map_err(err)
        }
        How::Trash => to_trash(home, &[p]),
        How::Remove | How::Cache => {
            if (i.id == "cowork-vm" || matches!(i.how, How::Cache)) && in_use(&p) {
                return Err("skipped: in use. Quit the app and try again".into());
            }
            if i.id == "trash" || i.id == "logs" {
                for c in children(&p) {
                    let dir = fs::symlink_metadata(&c).map_err(err)?.is_dir();
                    if dir { fs::remove_dir_all(&c) } else { fs::remove_file(&c) }.map_err(err)?;
                }
                return Ok(());
            }
            fs::remove_dir_all(&p).map_err(err)
        }
    }
}

fn clean(home: &Path, items: &[Item], ids: &[String], yes: bool, dry: bool) -> Result<(), String> {
    let keep = kept(home);
    let mut chosen = Vec::new();
    for id in ids {
        let i = items.iter().find(|i| &i.id == id).ok_or(format!("unknown item: {id} (nothing deleted)"))?;
        if i.tier == Tier::Listed {
            return Err(format!("{id} is yours or unknown; safesweep never deletes it"));
        }
        if keep.contains(id) {
            return Err(format!("{id} is on your keep list (~/.safesweep/keep)"));
        }
        chosen.push(i);
    }
    if chosen.is_empty() {
        return Err("name at least one item id".into());
    }
    let details: String = chosen.iter().map(|i| format!("{:>9}  {}  (lose: {})\n", human(i.size), i.id, i.lose)).collect();
    print!("{details}");
    if dry {
        println!("Dry run: nothing deleted.");
        return Ok(());
    }
    confirm(yes, "Delete permanently?", &details, "Yes, delete permanently")?;
    let before = free_bytes(home);
    let mut failed = 0;
    chosen.sort_by_key(|i| i.id != "trash"); // so nothing moved there in this run is lost
    for i in chosen {
        let result = delete(home, i);
        let note = match &result {
            Ok(()) => "deleted".to_string(),
            Err(e) => e.clone(),
        };
        failed += result.is_err() as u32;
        println!("{}: {note}", i.id);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        append(home, "history.log", &format!("{now}\t{}\t{}\t{note}", i.id, i.size)).ok();
    }
    if let (Some(a), Some(b)) = (before, free_bytes(home)) {
        println!("Real free space gained: {} (free now: {})", human(b.saturating_sub(a)), human(b));
    }
    if failed > 0 { Err(format!("{failed} item(s) not deleted")) } else { Ok(()) }
}

fn plist_value(app: &Path, key: &str) -> Option<String> {
    let o = Command::new("plutil")
        .args(["-extract", key, "raw", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

fn apps() -> Vec<(u64, String, String)> {
    let mut apps: Vec<(u64, String, String)> = children(&apps_dir())
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .map(|p| {
            let used = Command::new("mdls").args(["-name", "kMDItemLastUsedDate", "-raw"]).arg(&p).output();
            let used = used.map(|o| String::from_utf8_lossy(&o.stdout).chars().take(10).collect()).unwrap_or_default();
            (du(&p), file_name(&p).trim_end_matches(".app").to_string(), used)
        })
        .collect();
    apps.sort_by(|a, b| b.0.cmp(&a.0));
    apps
}

fn app_row((size, name, used): &(u64, String, String)) -> String {
    let used = if used.starts_with('2') { used.as_str() } else { "not recorded" };
    format!("{:>9}  {name}  (last opened: {used})", human(*size))
}

fn uninstall(home: &Path, name: &str, yes: bool, dry: bool) -> Result<(), String> {
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return Err("give an app name as shown by `safesweep apps`".into());
    }
    let app = apps_dir().join(format!("{}.app", name.trim_end_matches(".app")));
    if !fs::symlink_metadata(&app).map(|m| m.is_dir()).unwrap_or(false) {
        return Err(format!("no app called {name}"));
    }
    let id = plist_value(&app, "CFBundleIdentifier").unwrap_or_default();
    if id.starts_with("com.apple.") {
        return Err("Apple apps are not removed".into());
    }
    if in_use(&app.join("Contents/MacOS")) {
        return Err(format!("{name} is running. Quit it first"));
    }
    let mut targets = vec![app];
    // exact bundle id only: matching by app name could catch someone else's files
    if id.contains('.') && !id.contains('/') && !id.contains("..") {
        for (dir, suffix) in [
            ("Application Support", ""), ("Caches", ""), ("Logs", ""), ("Containers", ""),
            ("HTTPStorages", ""), ("WebKit", ""), ("Preferences", ".plist"),
            ("Saved Application State", ".savedState"),
        ] {
            let p = home.join("Library").join(dir).join(format!("{id}{suffix}"));
            if fs::symlink_metadata(&p).is_ok() {
                targets.push(p);
            }
        }
    }
    let mut details: String = targets.iter().map(|t| format!("{:>9}  {}\n", human(du(t)), t.display())).collect();
    details.push_str("Note: an app's Containers and Application Support folders can hold documents you made in it.\n");
    print!("{details}");
    if dry {
        println!("Dry run: nothing moved.");
        return Ok(());
    }
    confirm(yes, "Move these to Trash?", &details, "Yes, move to Trash")?;
    to_trash(home, &targets)?;
    println!("Moved to Trash. Space is freed when you empty it.");
    Ok(())
}

fn to_trash(home: &Path, targets: &[PathBuf]) -> Result<(), String> {
    let trash = home.join(".Trash");
    fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    for (n, t) in targets.iter().enumerate() {
        let dest = trash.join(format!("{stamp}-{n}-{}", file_name(t)));
        fs::rename(t, &dest).map_err(|e| format!("could not move {}: {e}. Drag it to Trash in Finder", t.display()))?;
        append(home, "history.log", &format!("{}\ttrashed\t{}\t{}", stamp / 1_000_000_000, t.display(), dest.display())).ok();
    }
    Ok(())
}

fn made_up_home() -> bool {
    std::env::var_os("SAFESWEEP_HOME").is_some()
}

/// Bundle ids of the apps that are installed now.
fn installed_ids(home: &Path) -> Vec<String> {
    let mut dirs = vec![apps_dir(), apps_dir().join("Utilities"), home.join("Applications")];
    if !made_up_home() {
        dirs.extend(["/System/Applications".into(), "/System/Applications/Utilities".into()]);
    }
    let subfolders: Vec<PathBuf> = dirs.iter().flat_map(|d| children(d)).filter(|p| p.is_dir() && p.extension().is_none()).collect();
    dirs.extend(subfolders);
    dirs.iter()
        .flat_map(|d| children(d))
        .filter(|p| p.extension().is_some_and(|e| e == "app"))
        .filter_map(|p| plist_value(&p, "CFBundleIdentifier"))
        .collect()
}

fn vendor(id: &str) -> String {
    id.split('.').take(2).collect::<Vec<_>>().join(".").to_lowercase()
}

/// Library folders named after an app that is no longer found. A guess, so they only ever go to the Trash.
/// Containers are left out on purpose: they can hold documents.
fn leftovers(home: &Path) -> Vec<PathBuf> {
    let installed: HashSet<String> = installed_ids(home).iter().map(|i| vendor(i)).collect();
    let mut out = Vec::new();
    for dir in ["Application Support", "Caches", "Logs", "HTTPStorages", "WebKit", "Preferences", "Saved Application State"] {
        for p in children(&home.join("Library").join(dir)) {
            let n = file_name(&p);
            let id = n.trim_end_matches(".plist").trim_end_matches(".savedState").trim_end_matches(".binarycookies");
            if id.matches('.').count() < 2 || id.contains(' ') || id.to_lowercase().starts_with("com.apple.") || installed.contains(&vendor(id)) {
                continue;
            }
            // Spotlight knows about apps kept in other places
            let elsewhere = !made_up_home()
                && Command::new("mdfind").arg(format!("kMDItemCFBundleIdentifier == '{}'", id.replace('\'', ""))).output().map_or(true, |o| !o.stdout.is_empty());
            if !elsewhere && fs::symlink_metadata(&p).is_ok_and(|m| !m.is_symlink()) && !in_use(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// Folders with nothing in them (a .DS_Store does not count).
fn empty_in(dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    for p in children(dir) {
        if !fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir()) || file_name(&p).starts_with('.') || p.extension().is_some() || p.join(".git").exists() {
            continue;
        }
        if fs::read_dir(&p).is_ok_and(|r| r.flatten().all(|e| e.file_name() == ".DS_Store")) {
            out.push(p);
        } else if depth > 0 {
            empty_in(&p, depth - 1, out);
        }
    }
}

fn empties(home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for top in ["Downloads", "Documents", "Desktop"] {
        empty_in(&home.join(top), 4, &mut out);
    }
    out
}

fn path_row(p: &Path) -> String {
    format!("{:>9}  {}", human(du(p)), p.display())
}

/// Leftovers and empty folders: list, pick, then explore or move to Trash.
/// Without a terminal only paths from the list itself are accepted.
fn tidy(home: &Path, found: Vec<PathBuf>, paths: &[String], note: &str, yes: bool, dry: bool) -> Result<(), String> {
    if found.is_empty() {
        println!("Nothing found.");
        return Ok(());
    }
    let interactive = paths.is_empty() && io::stdin().is_terminal();
    let chosen: Vec<PathBuf> = if interactive {
        let rows: Vec<String> = found.iter().map(|p| path_row(p)).collect();
        tick(&format!("{note}\nTick the ones to look at or remove."), &rows)?.into_iter().map(|i| found[i].clone()).collect()
    } else if paths.is_empty() {
        println!("{note}");
        found.iter().for_each(|p| println!("{}", path_row(p)));
        return Ok(());
    } else {
        let mut v = Vec::new();
        for p in paths {
            v.push(found.iter().find(|f| f.as_os_str() == p.as_str()).ok_or(format!("not on the list: {p} (nothing moved)"))?.clone());
        }
        v
    };
    if chosen.is_empty() {
        return Ok(());
    }
    let details: String = chosen.iter().map(|p| format!("{}\n", path_row(p))).collect();
    if interactive {
        loop {
            match choose(&format!("{details}\nWhat should happen to these?"), &["Nothing, go back", "Move them to Trash", "Show them in Finder first"])? {
                Some(1) => break,
                Some(2) => chosen.iter().for_each(|p| {
                    Command::new("open").arg("-R").arg(p).status().ok();
                }),
                _ => return Ok(()),
            }
        }
    } else {
        print!("{details}");
    }
    if dry {
        println!("Dry run: nothing moved.");
        return Ok(());
    }
    confirm(yes || interactive, "Move these to Trash?", &details, "Yes, move to Trash")?;
    to_trash(home, &chosen)?;
    println!("Moved to Trash. You can put them back from there.");
    Ok(())
}

const LEFTOVER_NOTE: &str = "No installed app was found for these. This is a guess: they may belong to a command-line tool or hold documents. Look first.";
const EMPTY_NOTE: &str = "Folders with nothing in them.";

/// Well-known free tools. Only these can be installed.
const TOOLS: [(&str, &str); 6] = [
    ("the-unarchiver", "The Unarchiver: open zip, rar and 7z files"),
    ("appcleaner", "AppCleaner: remove apps with their files"),
    ("stats", "Stats: memory, processor and disk in the menu bar"),
    ("rectangle", "Rectangle: arrange windows"),
    ("lulu", "LuLu: ask before apps connect to the internet (Objective-See)"),
    ("knockknock", "KnockKnock: show what starts by itself, to spot malware (Objective-See)"),
];

fn brew() -> Option<&'static str> {
    if made_up_home() {
        return None;
    }
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"].into_iter().find(|p| Path::new(p).exists())
}

fn install(names: &[String], yes: bool, dry: bool) -> Result<(), String> {
    for n in names {
        if !TOOLS.iter().any(|t| t.0 == n) {
            return Err(format!("{n} is not on the tool list (nothing installed)"));
        }
    }
    let details: String = names.iter().map(|n| format!("{n}\n")).collect();
    print!("{details}");
    if dry {
        println!("Dry run: nothing installed.");
        return Ok(());
    }
    let brew = brew().ok_or("Homebrew is needed to install. Get it from https://brew.sh")?;
    confirm(yes, "Download and install these with Homebrew?", &details, "Yes, install")?;
    let ok = Command::new(brew).args(["install", "--cask"]).args(names).status().map_err(|e| e.to_string())?.success();
    if ok { Ok(()) } else { Err("Homebrew could not install everything".into()) }
}

fn say(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd).args(args).env("HOMEBREW_NO_AUTO_UPDATE", "1").output().map_or("could not check".into(), |o| {
        (String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr)).trim().to_string()
    })
}

/// Read-only: the Mac's own protections, waiting updates, and what starts by itself.
fn check(home: &Path) {
    println!("Protection");
    println!("  Disk encryption: {}", say("/usr/bin/fdesetup", &["status"]));
    println!("  Firewall: {}", say("/usr/libexec/ApplicationFirewall/socketfilterfw", &["--getglobalstate"]));
    println!("  Gatekeeper: {}", say("/usr/sbin/spctl", &["--status"]));
    println!("  {}", say("/usr/bin/csrutil", &["status"]));
    println!("\nStarts by itself");
    let mut dirs = vec![home.join("Library/LaunchAgents")];
    if !made_up_home() {
        dirs.extend(["/Library/LaunchAgents".into(), "/Library/LaunchDaemons".into()]);
    }
    dirs.iter().flat_map(|d| children(d)).for_each(|p| println!("  {}", p.display()));
    println!("\nAsking Apple for updates, this can take a minute...");
    println!("{}", say("/usr/sbin/softwareupdate", &["-l"]));
    if let Some(b) = brew() {
        let old = say(b, &["outdated"]);
        println!("\nHomebrew updates (as of its last refresh):\n{}", if old.is_empty() { "none" } else { &old });
    }
}

fn security_menu(home: &Path, dry: bool) -> Result<(), String> {
    check(home);
    pause();
    loop {
        match choose("What next?", &["Back", "Open Software Update", "Open Privacy & Security", "Update Homebrew"])? {
            Some(1) => {
                say("/usr/bin/open", &["x-apple.systempreferences:com.apple.Software-Update-Settings.extension"]);
            }
            Some(2) => {
                say("/usr/bin/open", &["x-apple.systempreferences:com.apple.preference.security"]);
            }
            Some(3) => match brew() {
                Some(b) if !dry && choose("Update everything installed with Homebrew?", &["No", "Yes, update"])? == Some(1) => {
                    Command::new(b).arg("upgrade").status().map_err(|e| e.to_string())?;
                    pause();
                }
                _ => {}
            },
            _ => return Ok(()),
        }
    }
}

fn days_ago(days: u32) -> String {
    say("/bin/date", &[&format!("-v-{days}d"), "+%Y-%m-%d"])
}

fn apps_menu(home: &Path, dry: bool) -> Result<(), String> {
    loop {
        match choose("Apps", &["Most used", "Not opened in 3 months", "Remove any app", "Install useful free tools", "Back"])? {
            Some(0) => {
                println!("Counting...");
                let mut used: Vec<(u64, String)> = children(&apps_dir())
                    .into_iter()
                    .filter(|p| p.extension().is_some_and(|e| e == "app"))
                    .filter_map(|p| {
                        let n: u64 = say("/usr/bin/mdls", &["-name", "kMDItemUseCount", "-raw", &p.to_string_lossy()]).parse().ok()?;
                        Some((n, file_name(&p).trim_end_matches(".app").to_string()))
                    })
                    .collect();
                used.sort_by(|a, b| b.cmp(a));
                if used.is_empty() {
                    println!("macOS has no usage counts for your apps.");
                }
                used.iter().take(15).for_each(|(n, name)| println!("{n:>6} times  {name}"));
                pause();
            }
            Some(1) => {
                println!("Measuring apps...");
                let cut = days_ago(90);
                // apps with no recorded date are left out: that does not mean unused
                let old: Vec<_> = apps().into_iter().filter(|a| a.2.starts_with('2') && a.2 < cut).collect();
                pick_app(home, &old, dry)?;
            }
            Some(2) => {
                println!("Measuring apps...");
                pick_app(home, &apps(), dry)?;
            }
            Some(3) => {
                let rows: Vec<String> = TOOLS.iter().map(|t| t.1.to_string()).collect();
                let names: Vec<String> = tick("Tick what to install.", &rows)?.into_iter().map(|i| TOOLS[i].0.to_string()).collect();
                if !names.is_empty() {
                    if let Err(e) = install(&names, false, dry) {
                        println!("safesweep: {e}");
                    }
                    pause();
                }
            }
            _ => return Ok(()),
        }
    }
}

fn pick_app(home: &Path, list: &[(u64, String, String)], dry: bool) -> Result<(), String> {
    if list.is_empty() {
        println!("No apps to show.");
        pause();
        return Ok(());
    }
    let rows: Vec<String> = list.iter().map(app_row).collect();
    if let Some(v) = select("Which app should go?", &rows, false).map_err(|e| e.to_string())? {
        if let Err(e) = uninstall(home, &list[v[0]].1, false, dry) {
            println!("safesweep: {e}");
        }
        pause();
    }
    Ok(())
}

fn stty(args: &[&str]) {
    Command::new("stty").args(args).status().ok();
}

/// Arrow-key list. `multi` ticks rows with space; otherwise enter picks the highlighted row. None means back.
fn select(title: &str, rows: &[String], multi: bool) -> io::Result<Option<Vec<usize>>> {
    if rows.is_empty() {
        return Ok(None);
    }
    let mut on = vec![false; rows.len()];
    let (mut at, mut top) = (0usize, 0usize);
    // -isig: Ctrl-C arrives as a byte, so the terminal is always restored
    stty(&["-icanon", "-echo", "-isig", "min", "1"]);
    let mut key = [0u8; 8];
    let help = if multi { "Up/down move, space tick, a all, enter continue, q back" } else { "Up/down move, enter choose, q back" };
    let result = loop {
        top = top.clamp(at.saturating_sub(14), at);
        print!("\x1b[2J\x1b[H{title}\n\n");
        for (i, row) in rows.iter().enumerate().skip(top).take(15) {
            let tick = if !multi { "" } else if on[i] { "[x] " } else { "[ ] " };
            println!("{} {tick}{row}", if i == at { ">" } else { " " });
        }
        if multi {
            println!("\n{} of {}, {} ticked", at + 1, rows.len(), on.iter().filter(|t| **t).count());
        }
        println!("\n{help}");
        io::stdout().flush()?;
        let n = match io::stdin().read(&mut key) {
            Ok(0) => break Ok(None),
            Ok(n) => n,
            Err(e) => break Err(e),
        };
        match &key[..n] {
            b"\x1b[A" | b"k" => at = at.saturating_sub(1),
            b"\x1b[B" | b"j" => at = (at + 1).min(rows.len() - 1),
            b" " if multi => on[at] = !on[at],
            b"a" if multi => {
                let all = on.iter().all(|t| *t);
                on.iter_mut().for_each(|t| *t = !all);
            }
            b"\n" | b"\r" => break Ok(Some(if multi { (0..rows.len()).filter(|&i| on[i]).collect() } else { vec![at] })),
            b"q" | b"\x03" => break Ok(None),
            _ => {}
        }
    };
    stty(&["icanon", "echo", "isig"]);
    result
}

fn choose(title: &str, options: &[&str]) -> Result<Option<usize>, String> {
    let rows: Vec<String> = options.iter().map(|o| o.to_string()).collect();
    Ok(select(title, &rows, false).map_err(|e| e.to_string())?.map(|v| v[0]))
}

fn tick(title: &str, rows: &[String]) -> Result<Vec<usize>, String> {
    Ok(select(title, rows, true).map_err(|e| e.to_string())?.unwrap_or_default())
}

/// Keeps a result on screen until the user is ready.
fn pause() {
    print!("\nPress any key to go back to the menu.");
    io::stdout().flush().ok();
    stty(&["-icanon", "-echo", "min", "1"]);
    let _ = io::stdin().read(&mut [0u8; 8]);
    stty(&["icanon", "echo"]);
}

fn item_row(i: &Item) -> String {
    format!("{:>9}  {:<6} {}", human(i.size), tier_name(i.tier), i.name.chars().take(55).collect::<String>())
}

/// Scan and return what may still be deleted.
fn deletable(home: &Path, deep: bool) -> (Vec<Item>, Vec<usize>) {
    println!("Scanning, this can take a few minutes...");
    let items = scan(home, deep);
    let keep = kept(home);
    let open = (0..items.len()).filter(|&n| items[n].tier != Tier::Listed && !keep.contains(&items[n].id)).collect();
    (items, open)
}

fn free_up(home: &Path, dry: bool, deep: bool) -> Result<(), String> {
    let (items, open) = deletable(home, deep);
    if open.is_empty() {
        println!("Nothing to clear.");
        return Ok(());
    }
    let rows: Vec<String> = open.iter().map(|&n| item_row(&items[n])).collect();
    let ids: Vec<String> = tick("Tick what you want to deal with.", &rows)?.iter().map(|&i| items[open[i]].id.clone()).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let picked: Vec<&Item> = ids.iter().filter_map(|id| items.iter().find(|i| &i.id == id)).collect();
    let details: String = picked.iter().map(|i| format!("{:>9}  {}  (lose: {})\n", human(i.size), i.id, i.lose)).collect();
    loop {
        let title = format!("{details}\nWhat should happen to these?");
        match choose(&title, &["Nothing, go back", "Delete them permanently", "Keep them for good", "Show them in Finder first"])? {
            Some(1) => return clean(home, &items, &ids, true, dry),
            Some(2) => {
                for id in &ids {
                    append(home, "keep", id).map_err(|e| e.to_string())?;
                }
                println!("Added to your keep list.");
                return Ok(());
            }
            Some(3) => {
                for i in &picked {
                    Command::new("open").arg("-R").arg(home.join(&i.path)).status().ok();
                }
            }
            _ => return Ok(()),
        }
    }
}

fn keep_new(home: &Path) -> Result<(), String> {
    let (items, open) = deletable(home, true);
    let rows: Vec<String> = open.iter().map(|&n| item_row(&items[n])).collect();
    for i in tick("Tick what safesweep should never delete.", &rows)? {
        append(home, "keep", &items[open[i]].id).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn keep_menu(home: &Path) -> Result<(), String> {
    match choose("Keep list", &["Add items", "Remove items", "Back"])? {
        Some(0) => keep_new(home),
        Some(1) => {
            let mut list: Vec<String> = kept(home).into_iter().collect();
            list.sort();
            if list.is_empty() {
                println!("Your keep list is empty.");
                pause();
                return Ok(());
            }
            let gone = tick("Tick what to take off the keep list.", &list)?;
            let rest: String = list.iter().enumerate().filter(|(n, _)| !gone.contains(n)).map(|(_, id)| format!("{id}\n")).collect();
            if gone.is_empty() {
                return Ok(());
            }
            fs::write(state_file(home, "keep"), rest).map_err(|e| e.to_string())
        }
        _ => Ok(()),
    }
}

fn menu(home: &Path, dry: bool) -> Result<(), String> {
    if !io::stdin().is_terminal() {
        return Err("run `safesweep scan` here; the menu needs a terminal".into());
    }
    loop {
        let title = format!("SafeSweep{}   Free: {}", if dry { " (dry run)" } else { "" }, human(free_bytes(home).unwrap_or(0)));
        let options = ["Free up space", "Deep clean", "Leftovers from removed apps", "Empty folders", "Apps", "Security and updates", "Find duplicate files", "Keep list", "Quit"];
        let result = match choose(&title, &options)? {
            Some(0) => free_up(home, dry, false),
            Some(1) => free_up(home, dry, true),
            Some(2) => {
                println!("Looking...");
                tidy(home, leftovers(home), &[], LEFTOVER_NOTE, false, dry)
            }
            Some(3) => tidy(home, empties(home), &[], EMPTY_NOTE, false, dry),
            Some(n @ (4 | 5 | 7)) => {
                let r = match n {
                    4 => apps_menu(home, dry),
                    5 => security_menu(home, dry),
                    _ => keep_menu(home),
                };
                if let Err(e) = r {
                    println!("safesweep: {e}");
                    pause();
                }
                continue;
            }
            Some(6) => {
                println!("Comparing files...");
                dups(home);
                Ok(())
            }
            _ => return Ok(()),
        };
        if let Err(e) = result {
            println!("safesweep: {e}");
        }
        pause();
    }
}

fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    let (mut a, mut b) = (fs::File::open(a)?, fs::File::open(b)?);
    let (mut x, mut y) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(b.read(&mut y)? == 0);
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

fn files_by_size(dir: &Path, seen: &mut HashSet<(u64, u64)>, out: &mut BTreeMap<u64, Vec<PathBuf>>) {
    for p in children(dir) {
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        let n = file_name(&p);
        if m.is_file() && m.len() >= 10_000_000 && m.blocks() > 0 && seen.insert((m.dev(), m.ino())) {
            out.entry(m.len()).or_default().push(p);
        } else if m.is_dir() && !n.starts_with('.') && n != "node_modules" && !n.ends_with(".app") && !n.ends_with("library") {
            files_by_size(&p, seen, out);
        }
    }
}

/// Same-content files in the user's own folders. Listed only.
fn dups(home: &Path) {
    let mut sizes = BTreeMap::new();
    let mut seen = HashSet::new();
    for top in ["Downloads", "Documents", "Desktop", "Movies"] {
        files_by_size(&home.join(top), &mut seen, &mut sizes);
    }
    let mut extra = 0;
    for (size, files) in sizes.into_iter().rev() {
        let mut groups: Vec<Vec<PathBuf>> = Vec::new();
        for f in files {
            match groups.iter_mut().find(|g| same_content(&g[0], &f).unwrap_or(false)) {
                Some(g) => g.push(f),
                None => groups.push(vec![f]),
            }
        }
        for g in groups.iter().filter(|g| g.len() > 1) {
            println!("\n{} each, {} copies:", human(size), g.len());
            g.iter().for_each(|f| println!("  {}", f.display()));
            extra += size * (g.len() as u64 - 1);
        }
    }
    println!("\nExtra copies: up to {}. Nothing was deleted; macOS copies can share space.", human(extra));
}

const HELP: &str = "safesweep: see what fills your Mac and clear it safely
  safesweep                          menu: arrow keys to choose, space to tick
  safesweep scan [--deep] [--json]   list only, changes nothing
  safesweep leftovers [path...]      files of apps no longer installed (to Trash)
  safesweep empty [path...]          empty folders (to Trash)
  safesweep check                    protections, updates, startup items (read-only)
  safesweep install <tool>...        well-known free tools, via Homebrew
  safesweep clean <id>... [--dry-run] [--yes]
  safesweep keep <id>                never delete this item
  safesweep dups                 files with identical content (lists only)
  safesweep apps                     apps by size and last opened
  safesweep uninstall <name> [--yes] move an app and its leftovers to Trash";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let mut flag = |f: &str| {
        let had = args.iter().any(|a| a == f);
        args.retain(|a| a != f);
        had
    };
    let (yes, dry, as_json, deep) = (flag("--yes"), flag("--dry-run"), flag("--json"), flag("--deep"));
    let home = home();
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();
    let result = match args.first().map(String::as_str) {
        None => menu(&home, dry),
        Some("scan") => {
            print_items(&home, &scan(&home, deep), as_json);
            Ok(())
        }
        Some("clean") if rest.is_empty() && io::stdin().is_terminal() => free_up(&home, dry, deep),
        Some("clean") => clean(&home, &scan(&home, true), &rest, yes, dry),
        Some("keep") if rest.is_empty() && io::stdin().is_terminal() => keep_menu(&home),
        Some("keep") if rest.len() == 1 => {
            if scan(&home, true).iter().any(|i| i.id == rest[0]) {
                append(&home, "keep", &rest[0]).map_err(|e| e.to_string())
            } else {
                Err(format!("unknown item: {} (nothing was added to the keep list)", rest[0]))
            }
        }
        Some("dups") => {
            dups(&home);
            Ok(())
        }
        Some("apps") => {
            apps().iter().for_each(|a| println!("{}", app_row(a)));
            Ok(())
        }
        Some("uninstall") if rest.is_empty() && io::stdin().is_terminal() => apps_menu(&home, dry),
        Some("uninstall") if !rest.is_empty() => uninstall(&home, &rest.join(" "), yes, dry),
        Some("leftovers") => tidy(&home, leftovers(&home), &rest, LEFTOVER_NOTE, yes, dry),
        Some("empty") => tidy(&home, empties(&home), &rest, EMPTY_NOTE, yes, dry),
        Some("check") => {
            check(&home);
            Ok(())
        }
        Some("install") if !rest.is_empty() => install(&rest, yes, dry),
        _ => {
            println!("{HELP}");
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("safesweep: {e}");
        std::process::exit(1);
    }
}
