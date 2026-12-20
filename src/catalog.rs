use crate::config::Config;
use crate::search::{Match, Name, TypoMatcher, Usage, fuzzy, is_unique_prefix, query_letters};
use objc2::rc::Retained;
use objc2_app_kit::{NSImage, NSWorkspace};
use objc2_foundation::{
    NSArray, NSBundle, NSDictionary, NSFileManager, NSMutableDictionary, NSNumber, NSString,
    NSUserDefaults, ns_string,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

// Keep the original bundle identifier in Info.plist to preserve saved launch history.
const SELF_BUNDLE_ID: &str = "local.launcher";

pub struct App {
    bundle_id: Option<String>,
    pub name: Name,
    pub path: String,
    usage: Usage,
    priority: usize,
}

impl App {
    pub fn key(&self) -> &str {
        self.bundle_id.as_deref().unwrap_or(&self.path)
    }
}

pub struct ResultRow {
    pub app: usize,
    pub matched: Match,
}

#[derive(Default)]
pub struct SearchResults {
    pub rows: Vec<ResultRow>,
    from_typo: bool,
}

impl SearchResults {
    pub fn allows_instant(&self, catalog: &Catalog, query: &str) -> bool {
        !self.from_typo
            && is_unique_prefix(
                query,
                self.rows.iter().map(|row| &catalog.app(row.app).name),
            )
    }
}

pub struct Catalog {
    apps: Vec<App>,
    visible: Vec<usize>,
    icons: HashMap<String, Retained<NSImage>>,
    workspace: Retained<NSWorkspace>,
}

impl Catalog {
    pub fn new() -> Self {
        Self {
            apps: Vec::new(),
            visible: Vec::new(),
            icons: HashMap::new(),
            workspace: NSWorkspace::sharedWorkspace(),
        }
    }

    pub fn replace_apps(&mut self, apps: Vec<App>, config: &Config, history: &History) {
        let paths: HashSet<_> = apps.iter().map(|app| &app.path).collect();
        self.icons.retain(|path, _| paths.contains(path));
        self.apps = apps;
        self.prepare(config, history);
    }

    pub fn prepare(&mut self, config: &Config, history: &History) {
        self.visible.clear();
        for (index, app) in self.apps.iter_mut().enumerate() {
            app.usage = history.get(app.key());
            let matches = |entry: &String| {
                app.name.order() == entry
                    || app
                        .bundle_id
                        .as_deref()
                        .is_some_and(|id| id.eq_ignore_ascii_case(entry))
            };
            if config.hidden.iter().any(matches) {
                continue;
            }
            app.priority = config
                .priority
                .iter()
                .position(matches)
                .unwrap_or(usize::MAX);
            self.visible.push(index);
        }
    }

    pub fn count(&self) -> usize {
        self.visible.len()
    }

    pub fn search(&self, query: &str) -> SearchResults {
        let now = timestamp();
        let query = query_letters(query);
        let mut matches = self
            .visible
            .iter()
            .filter_map(|&app| {
                Some(ResultRow {
                    app,
                    matched: fuzzy(&self.app(app).name, &query)?,
                })
            })
            .collect::<Vec<_>>();
        let mut from_typo = false;
        if matches.is_empty()
            && !self.visible.is_empty()
            && let Some(mut matcher) = TypoMatcher::new(&query)
        {
            matches.extend(self.visible.iter().filter_map(|&app| {
                Some(ResultRow {
                    app,
                    matched: matcher.find(&self.app(app).name)?,
                })
            }));
            from_typo = !matches.is_empty();
        }
        matches.sort_unstable_by(|left, right| {
            let a = self.app(left.app);
            let b = self.app(right.app);
            a.priority
                .cmp(&b.priority)
                .then_with(|| right.matched.score.cmp(&left.matched.score))
                .then_with(|| b.usage.weight(now).cmp(&a.usage.weight(now)))
                .then_with(|| a.name.order().cmp(b.name.order()))
                .then_with(|| a.path.cmp(&b.path))
        });
        SearchResults {
            rows: matches,
            from_typo,
        }
    }

    pub fn app(&self, index: usize) -> &App {
        &self.apps[index]
    }

    pub fn icon(&mut self, index: usize) -> Retained<NSImage> {
        let path = &self.apps[index].path;
        if let Some(icon) = self.icons.get(path) {
            return icon.clone();
        }
        let icon = self.workspace.iconForFile(&NSString::from_str(path));
        self.icons.insert(path.clone(), icon.clone());
        icon
    }

    pub fn workspace(&self) -> Retained<NSWorkspace> {
        self.workspace.clone()
    }
}

pub fn discover(home: &Path) -> Vec<App> {
    let mut paths = Vec::new();
    for root in [
        home.join("Applications"),
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Library/CoreServices/Applications"),
    ] {
        let start = paths.len();
        app_paths(&root, &mut paths);
        paths[start..].sort_unstable();
    }
    // Finder is the user-facing application in CoreServices itself.
    paths.push(PathBuf::from("/System/Library/CoreServices/Finder.app"));

    let manager = NSFileManager::new();
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter_map(|path| {
            let path = path.to_str()?;
            let native_path = NSString::from_str(path);
            let bundle = NSBundle::bundleWithPath(&native_path)?;
            let info = bundle.infoDictionary()?;
            let agent = |key| {
                info.objectForKey(key)
                    .and_then(|value| {
                        value
                            .downcast::<NSNumber>()
                            .ok()
                            .map(|value| value.boolValue())
                    })
                    .unwrap_or(false)
            };
            if agent(ns_string!("LSBackgroundOnly")) || bundle.executableURL().is_none() {
                return None;
            }
            let bundle_id = bundle.bundleIdentifier().map(|id| id.to_string());
            let key = bundle_id.as_deref().unwrap_or(path);
            if key == SELF_BUNDLE_ID || !seen.insert(key.to_owned()) {
                return None;
            }
            let name = bundle
                .localizedInfoDictionary()
                .and_then(|info| {
                    info.objectForKey(ns_string!("CFBundleDisplayName"))
                        .and_then(|value| value.downcast::<NSString>().ok())
                })
                .map(|name| name.to_string())
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| manager.displayNameAtPath(&native_path).to_string());
            let name = name.strip_suffix(".app").unwrap_or(&name);
            Some(App {
                bundle_id,
                name: Name::new(name.to_owned()),
                path: path.to_owned(),
                usage: Usage::default(),
                priority: usize::MAX,
            })
        })
        .collect()
}

fn app_paths(dir: &Path, apps: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.as_encoded_bytes().starts_with(b".") {
            continue;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        match path.extension().and_then(|extension| extension.to_str()) {
            Some(extension) if extension.eq_ignore_ascii_case("app") => {
                if kind.is_dir() || (kind.is_symlink() && path.is_dir()) {
                    apps.push(path);
                }
            }
            Some("bundle" | "framework" | "plugin" | "appex" | "xpc" | "kext" | "pkg") => {}
            _ if kind.is_dir() => app_paths(&path, apps),
            _ => {}
        }
    }
}

#[derive(Default)]
pub struct History {
    entries: HashMap<String, Usage>,
}

impl History {
    pub fn load() -> Self {
        let mut history = Self::default();
        let Some(entries) =
            NSUserDefaults::standardUserDefaults().dictionaryForKey(ns_string!("LaunchHistory"))
        else {
            return history;
        };
        for key in entries.keys() {
            let Some(pair) = entries
                .objectForKey(&key)
                .and_then(|value| value.downcast::<NSArray>().ok())
            else {
                continue;
            };
            if pair.count() != 2 {
                continue;
            }
            let Ok(launches) = pair.objectAtIndex(0).downcast::<NSNumber>() else {
                continue;
            };
            let Ok(last) = pair.objectAtIndex(1).downcast::<NSNumber>() else {
                continue;
            };
            history.entries.insert(
                key.to_string(),
                Usage {
                    launches: launches.unsignedIntValue(),
                    last_launch: last.unsignedLongLongValue(),
                },
            );
        }
        history
    }

    pub fn record(key: &str) {
        static WRITE_LOCK: Mutex<()> = Mutex::new(());
        let Ok(_guard) = WRITE_LOCK.lock() else {
            return;
        };
        let mut history = Self::load();
        let usage = history.entries.entry(key.to_owned()).or_default();
        usage.launches = usage.launches.saturating_add(1);
        usage.last_launch = timestamp();
        let values = NSMutableDictionary::<NSString, NSArray<NSNumber>>::new();
        for (key, usage) in history.entries {
            let count = NSNumber::new_u32(usage.launches);
            let last = NSNumber::new_u64(usage.last_launch);
            let pair = NSArray::from_retained_slice(&[count, last]);
            values.insert(&*NSString::from_str(&key), &pair);
        }
        let dict: &NSDictionary<NSString, NSArray<NSNumber>> = &values;
        // The dictionary contains only property-list types.
        unsafe {
            NSUserDefaults::standardUserDefaults()
                .setObject_forKey(Some(dict), ns_string!("LaunchHistory"))
        };
    }

    fn get(&self, key: &str) -> Usage {
        self.entries.get(key).copied().unwrap_or_default()
    }
}

fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str, bundle_id: &str) -> App {
        App {
            bundle_id: Some(bundle_id.to_owned()),
            name: Name::new(name.to_owned()),
            path: format!("/Applications/{name}.app"),
            usage: Usage::default(),
            priority: usize::MAX,
        }
    }

    fn names<'a>(catalog: &'a Catalog, query: &str) -> Vec<&'a str> {
        catalog
            .search(query)
            .rows
            .iter()
            .map(|row| catalog.app(row.app).name.text.as_str())
            .collect()
    }

    #[test]
    fn orders_visible_matches_by_priority_then_score_and_history() {
        let mut config = Config::default();
        config.priority = ["com.test.iterm", "terminal", "iterm", "chess", "unknown"]
            .map(String::from)
            .into();
        config.hidden.push("com.test.chess".into());
        let mut history = History::default();
        history.entries.insert(
            "com.test.xterm".into(),
            Usage {
                launches: 3,
                last_launch: timestamp(),
            },
        );
        let mut catalog = Catalog::new();
        catalog.replace_apps(
            vec![
                app("Terminal", "com.test.terminal"),
                app("iTerm", "com.test.iTerm"),
                app("Chess", "com.test.Chess"),
                app("Term", "com.test.term"),
                app("XTerm", "com.test.xterm"),
            ],
            &config,
            &history,
        );

        assert_eq!(catalog.count(), 4);
        assert_eq!(names(&catalog, ""), ["iTerm", "Terminal", "XTerm", "Term"]);
        assert_eq!(
            names(&catalog, "term"),
            ["iTerm", "Terminal", "Term", "XTerm"]
        );
        assert_eq!(names(&catalog, "terminal"), ["Terminal"]);
        assert!(names(&catalog, "Chess").is_empty());
    }

    #[test]
    fn instant_considers_every_visible_fuzzy_match() {
        let mut config = Config::default();
        config.priority.push("terminal".into());
        let history = History::default();
        let mut catalog = Catalog::new();
        catalog.replace_apps(
            vec![
                app("Terminal", "com.test.terminal"),
                app("iTerm", "com.test.iterm"),
            ],
            &config,
            &history,
        );
        let instant =
            |catalog: &Catalog, query| catalog.search(query).allows_instant(catalog, query);

        assert!(!instant(&catalog, "TER"));
        config.hidden.push("iterm".into());
        catalog.prepare(&config, &history);
        assert!(instant(&catalog, "TER"));
        assert!(!instant(&catalog, ""));
    }

    #[test]
    fn typo_fallback_preserves_normal_matches_and_cannot_launch_instantly() {
        let mut config = Config::default();
        config.priority.push("firefox".into());
        let history = History::default();
        let mut catalog = Catalog::new();
        catalog.replace_apps(
            vec![
                app("Firefox", "com.test.firefox"),
                app("Fierfox Nightly", "com.test.nightly"),
            ],
            &config,
            &history,
        );

        let query = "fierfox";
        assert_eq!(names(&catalog, query), ["Fierfox Nightly"]);
        assert!(catalog.search(query).allows_instant(&catalog, query));

        config.hidden.push("com.test.nightly".into());
        catalog.prepare(&config, &history);
        assert_eq!(names(&catalog, query), ["Firefox"]);
        let results = catalog.search(query);
        assert!(!results.allows_instant(&catalog, query));
        assert!(!results.allows_instant(&catalog, "firefox"));
        assert!(
            catalog
                .search("firefox")
                .allows_instant(&catalog, "firefox")
        );
        assert_eq!(names(&catalog, "firefx"), ["Firefox"]);
        assert!(!catalog.search("firefx").from_typo);

        config.hidden.push("firefox".into());
        catalog.prepare(&config, &history);
        assert!(names(&catalog, query).is_empty());
    }

    #[test]
    fn typo_results_use_priority_then_edit_count_and_history() {
        let mut config = Config::default();
        let mut history = History::default();
        for key in ["com.test.firebox", "com.test.plus"] {
            history.entries.insert(
                key.into(),
                Usage {
                    launches: 1,
                    last_launch: timestamp(),
                },
            );
        }
        let mut catalog = Catalog::new();
        catalog.replace_apps(
            vec![
                app("Firefox Pro", "com.test.firefox"),
                app("Firebox Pro", "com.test.firebox"),
                app("Firefox Pro Plus", "com.test.plus"),
            ],
            &config,
            &history,
        );

        let query = "fierfoxpr";
        assert_eq!(
            names(&catalog, query),
            ["Firefox Pro Plus", "Firefox Pro", "Firebox Pro"]
        );
        config.priority.push("com.test.firebox".into());
        catalog.prepare(&config, &history);
        assert_eq!(
            names(&catalog, query),
            ["Firebox Pro", "Firefox Pro Plus", "Firefox Pro"]
        );
    }

    #[test]
    fn reloading_app_lists_restores_hidden_apps_with_history() {
        let path =
            std::env::temp_dir().join(format!("flick-app-lists-{}.toml", std::process::id()));
        fs::write(
            &path,
            r#"
priority = [" SAFARI ", "Finder", "safari", "unknown", " "]
hidden = [" ÉDITEUR ", "éditeur", "Find", ""]
"#,
        )
        .unwrap();
        let config = Config::load(&path).unwrap();

        let mut history = History::default();
        history.entries.insert(
            "com.test.editor".into(),
            Usage {
                launches: 1,
                last_launch: timestamp(),
            },
        );
        let mut catalog = Catalog::new();
        catalog.replace_apps(
            vec![
                app("Finder", "com.test.finder"),
                app("Safari", "com.test.safari"),
                app("Éditeur", "com.test.editor"),
            ],
            &config,
            &history,
        );
        assert_eq!(names(&catalog, ""), ["Safari", "Finder"]);

        fs::write(&path, r#"priority = ["com.test.FINDER"]"#).unwrap();
        let config = Config::load(&path).unwrap();
        fs::remove_file(path).unwrap();
        catalog.prepare(&config, &history);

        assert_eq!(catalog.count(), 3);
        assert_eq!(names(&catalog, ""), ["Finder", "Éditeur", "Safari"]);
    }
}
