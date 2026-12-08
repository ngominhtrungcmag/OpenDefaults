use crate::AssociationKind::{Extension, Protocol};
use crate::{ApplicationRef, AssociationKind, CoreError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WellKnownType {
    pub kind: AssociationKind,
    pub value: &'static str,
    pub category: &'static str,
    pub description: &'static str,
}

const fn known_type(
    kind: AssociationKind,
    value: &'static str,
    category: &'static str,
    description: &'static str,
) -> WellKnownType {
    WellKnownType {
        kind,
        value,
        category,
        description,
    }
}

pub fn well_known_types() -> &'static [WellKnownType] {
    static TYPES: &[WellKnownType] = &[
        known_type(Extension, "md", "Documents", "Markdown document"),
        known_type(Extension, "json", "Code", "JSON document"),
        known_type(Extension, "yaml", "Code", "YAML document"),
        known_type(Extension, "toml", "Code", "TOML configuration"),
        known_type(Extension, "rs", "Code", "Rust source"),
        known_type(Extension, "ts", "Code", "TypeScript source"),
        known_type(Extension, "tsx", "Code", "TypeScript JSX source"),
        known_type(Extension, "js", "Code", "JavaScript source"),
        known_type(Extension, "py", "Code", "Python source"),
        known_type(Extension, "cs", "Code", "C# source"),
        known_type(Extension, "sql", "Code", "SQL source"),
        known_type(Extension, "html", "Code", "HTML document"),
        known_type(Extension, "css", "Code", "CSS stylesheet"),
        known_type(Extension, "txt", "Documents", "Plain text document"),
        known_type(Extension, "pdf", "Documents", "PDF document"),
        known_type(Extension, "png", "Media", "PNG image"),
        known_type(Extension, "jpg", "Media", "JPEG image"),
        known_type(Extension, "svg", "Media", "SVG image"),
        known_type(Extension, "mp4", "Media", "MPEG-4 video"),
        known_type(Extension, "mp3", "Media", "MP3 audio"),
        known_type(Extension, "zip", "Archives", "ZIP archive"),
        known_type(Extension, "tar", "Archives", "TAR archive"),
        known_type(Extension, "gz", "Archives", "Gzip archive"),
        known_type(Protocol, "http", "Protocols", "HTTP URL"),
        known_type(Protocol, "https", "Protocols", "HTTPS URL"),
        known_type(Protocol, "mailto", "Protocols", "Email URL"),
        known_type(Protocol, "ssh", "Protocols", "SSH URL"),
        known_type(Protocol, "git", "Protocols", "Git URL"),
    ];
    TYPES
}

const ALIASES: &[(&str, &[&str])] = &[
    (
        "vscode",
        &[
            "Visual Studio Code",
            "com.microsoft.VSCode",
            "code.desktop",
            "VSCode.Source",
        ],
    ),
    (
        "cursor",
        &[
            "com.todesktop.230313mzl4w4u92",
            "cursor.desktop",
            "Cursor.Source",
        ],
    ),
    (
        "zed",
        &["dev.zed.Zed", "dev.zed.Zed.desktop", "zed.desktop"],
    ),
    (
        "rider",
        &[
            "JetBrains Rider",
            "com.jetbrains.rider",
            "jetbrains-rider.desktop",
        ],
    ),
    (
        "datagrip",
        &[
            "JetBrains DataGrip",
            "com.jetbrains.datagrip",
            "jetbrains-datagrip.desktop",
        ],
    ),
    (
        "chrome",
        &[
            "Google Chrome",
            "com.google.Chrome",
            "com.google.Chrome.desktop",
            "google-chrome.desktop",
            "ChromeHTML",
        ],
    ),
    (
        "firefox",
        &[
            "Mozilla Firefox",
            "org.mozilla.firefox",
            "org.mozilla.firefox.desktop",
            "firefox.desktop",
            "FirefoxURL",
            "FirefoxHTML",
        ],
    ),
    ("safari", &["com.apple.Safari"]),
    ("arc", &["company.thebrowser.Browser", "ArcURL", "ArcHTML"]),
    (
        "edge",
        &[
            "Microsoft Edge",
            "com.microsoft.edgemac",
            "microsoft-edge.desktop",
            "com.microsoft.Edge.desktop",
            "MSEdgeHTM",
        ],
    ),
    ("preview", &["com.apple.Preview"]),
    (
        "vlc",
        &[
            "VLC media player",
            "org.videolan.vlc",
            "vlc.desktop",
            "org.videolan.VLC.desktop",
        ],
    ),
    ("iterm", &["iTerm2", "com.googlecode.iterm2"]),
    (
        "terminal",
        &[
            "GNOME Terminal",
            "com.apple.Terminal",
            "org.gnome.Terminal.desktop",
        ],
    ),
    ("finder", &["com.apple.finder"]),
    (
        "thunderbird",
        &[
            "Mozilla Thunderbird",
            "org.mozilla.thunderbird",
            "thunderbird.desktop",
            "org.mozilla.Thunderbird.desktop",
            "Thunderbird.Url.mailto",
        ],
    ),
];

pub fn infer_portable_alias(native_id: &str, name: &str) -> Option<&'static str> {
    let native_id = native_id.trim();
    let name = name.trim();
    // Firefox appends an installation hash to these ProgIDs.
    let native_id = native_id
        .split_once('-')
        .filter(|(prefix, hash)| {
            (prefix.eq_ignore_ascii_case("FirefoxURL")
                || prefix.eq_ignore_ascii_case("FirefoxHTML"))
                && !hash.is_empty()
                && hash.bytes().all(|c| c.is_ascii_hexdigit())
        })
        .map_or(native_id, |(prefix, _)| prefix);
    let matches = |identity: &str| {
        ALIASES.iter().find_map(|(alias, ids)| {
            (identity.eq_ignore_ascii_case(alias)
                || ids.iter().any(|id| identity.eq_ignore_ascii_case(id)))
            .then_some(*alias)
        })
    };
    matches(native_id).or_else(|| matches(name))
}

/// Prefer an exact native ID, then a name or portable alias, then a substring.
pub fn resolve_app_query<'a>(
    query: &str,
    apps: &'a [ApplicationRef],
) -> Result<&'a ApplicationRef, CoreError> {
    let query = query.trim();
    if query.is_empty() || query.chars().any(char::is_control) {
        return Err(CoreError::InvalidInput("invalid application query".into()));
    }
    let search = query.to_lowercase();
    let mut best = None;
    let mut best_rank = 0;
    let mut ambiguous = false;
    for app in apps.iter().filter(|app| app.available) {
        let rank = if app.native_id.eq_ignore_ascii_case(query) {
            3
        } else if app.name.to_lowercase() == search
            || app
                .portable_alias
                .as_deref()
                .or_else(|| infer_portable_alias(&app.native_id, &app.name))
                .is_some_and(|alias| alias.eq_ignore_ascii_case(query))
        {
            2
        } else if app.native_id.to_lowercase().contains(&search)
            || app.name.to_lowercase().contains(&search)
        {
            1
        } else {
            continue;
        };
        if rank > best_rank {
            best = Some(app);
            best_rank = rank;
            ambiguous = false;
        } else if rank == best_rank {
            ambiguous = true;
        }
    }
    if ambiguous {
        return Err(CoreError::Ambiguous(query.into()));
    }
    best.ok_or_else(|| CoreError::NotFound(query.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str) -> ApplicationRef {
        ApplicationRef {
            portable_alias: None,
            native_id: id.into(),
            name: name.into(),
            executable_path: None,
            version: None,
            available: true,
            supported_types: Vec::new(),
        }
    }

    #[test]
    fn resolves_alias_and_partial_name_among_installed_apps() {
        let mut unavailable = app("com.google.Chrome", "Google Chrome");
        unavailable.available = false;
        let apps = [
            app("com.microsoft.VSCode", "Visual Studio Code"),
            app("org.example.editor.desktop", "Éditeur"),
            unavailable,
        ];
        assert_eq!(resolve_app_query(" VSCODE ", &apps).unwrap(), &apps[0]);
        assert_eq!(resolve_app_query("ÉDI", &apps).unwrap(), &apps[1]);
        assert!(matches!(
            resolve_app_query("chrome", &apps),
            Err(CoreError::NotFound(_))
        ));
        assert!(matches!(
            resolve_app_query(" ", &apps),
            Err(CoreError::InvalidInput(_))
        ));
    }

    #[test]
    fn rejects_ties_and_prefers_an_exact_native_id() {
        let apps = [
            app("code.desktop", "Visual Studio Code"),
            app("com.microsoft.VSCode", "Visual Studio Code"),
            app("code.desktop-helper", "Helper"),
        ];
        assert!(matches!(
            resolve_app_query("vscode", &apps),
            Err(CoreError::Ambiguous(_))
        ));
        assert_eq!(resolve_app_query("CODE.DESKTOP", &apps).unwrap(), &apps[0]);
    }

    #[test]
    fn infers_aliases_from_known_ids_and_names() {
        assert_eq!(
            infer_portable_alias("ChromeHTML", "Browser"),
            Some("chrome")
        );
        assert_eq!(
            infer_portable_alias("FirefoxURL-308046B0AF4A39CB", ""),
            Some("firefox")
        );
        assert_eq!(infer_portable_alias("org.example", "iTerm2"), Some("iterm"));
        assert_eq!(
            infer_portable_alias("org.example.Barcode", "Barcode Reader"),
            None
        );
    }
}
