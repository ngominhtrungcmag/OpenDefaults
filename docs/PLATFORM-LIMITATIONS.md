# Platform integration and limitations
Design assumptions require validation on actual supported OS releases before shipping.
## Windows
Use windows-rs, supported Win32/COM association queries and read-only Registry inspection for application discovery, ProgID and current choices. Open ms-settings:defaultapps for user-guided changes. Do not write protected UserChoice entries, forge hashes, disable UCPD or bypass consent. Enterprise policy/MDM is a separate future deployment mode. Batch restore is a guided plan, not a silent write. Re-query after the user returns.
## macOS
Use NSWorkspace, UniformTypeIdentifiers and Launch Services discovery as appropriate. Resolve extension to UTType and installed application bundle URL/ID; use supported setDefaultApplication APIs for content types and URL schemes. Handle OS prompts, asynchronous completion, errors and shared type mappings. Distinguish opening one file from changing all files of a content type. Test on Apple Silicon and Intel where supported.
## Linux
Use XDG MIME applications specification and GIO where available. Respect XDG_CONFIG_HOME, XDG_DATA_HOME, desktop-specific precedence, user/system desktop entries and mimeapps.list. Example: xdg-mime default code.desktop text/markdown (only if desktop entry exists). Discover desktop IDs, MIME types and scheme handlers; account for GNOME, KDE and XFCE differences, sandboxed applications and missing desktop sessions. Preserve unrelated entries; avoid root writes.
## References to validate during implementation
- https://learn.microsoft.com/en-us/windows/win32/shell/default-programs
- https://developer.apple.com/documentation/appkit/nsworkspace
- https://developer.apple.com/documentation/uniformtypeidentifiers
- https://specifications.freedesktop.org/mime-apps-spec/latest/
- https://v2.tauri.app/
