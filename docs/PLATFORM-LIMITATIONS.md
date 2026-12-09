# Platform integration and limitations

The desktop and CLI share typed plans and platform adapters. A stale direct-write scope requires a fresh preview. On macOS and Linux, desktop Verify compares the previewed native type with the fresh observation. A changed type reports `Conflict` and a missing type reports `Unknown`.

## Windows

- The adapter supports extensions and URL schemes through the default open action. Content-type keys and role-specific requests are unsupported. Candidates come from the selected association, including `OpenWithProgids` and `RegisteredApplications` discovery.
- Shell/COM `IApplicationAssociationRegistration::QueryCurrentDefault` supplies effective defaults. Registry data supplies read-only discovery and ProgID metadata. An absent default requires affirmative Shell evidence. `ERROR_NO_ASSOCIATION`, null or empty Shell strings, and unreliable identities are inconclusive. Other Shell failures surface with HRESULT details on direct queries and become `Unknown` for the affected catalog row or verification.
- Legacy protocol commands and bare executable or script names leave the ProgID `Unknown`, even when an executable matches a candidate. Verification requires a reliable Shell ProgID, including Registry metadata for qualified `Applications` identities and protocol ProgIDs. A confirmed different identity yields `Conflict`.
- Confirming opens Windows Default Apps through `ms-settings:defaultapps` and returns `PendingUser`. Select the app there and return for a fresh Verify. The adapter leaves protected `UserChoice` entries and UCPD intact.

[Microsoft Default Programs documentation](https://learn.microsoft.com/en-us/windows/win32/shell/default-programs)

## macOS

- The adapter uses NSWorkspace and Uniform Type Identifiers. Content-type queries, compatible-app queries and writes require macOS 12 or later. Extensions and MIME strings resolve to a UTType. Changing a shared UTType affects every extension mapped to it. The preview lists the type and known extension keys. Protocol plans scope the change to a scheme.
- Writes require a declared UTType or supported scheme and an installed bundle NSWorkspace can resolve. Role-specific changes and verification are unsupported. Unresolved or dynamic UTTypes and the `file:` scheme are unsupported for writes.
- Under the native-key marker lock, the adapter rechecks the prior handler, native type or scheme, and affected keys before invoking NSWorkspace on the resolved target. An active request for that key blocks overlapping changes. macOS may prompt for consent. A timeout or a mismatched read during a relevant active request returns `Requested`. A fresh matching bundle ID can yield `Verified` while the request is active. The completion callback owns marker cleanup.
- Global discovery scans `/Applications`, `/System/Applications`, `/System/Applications/Utilities`, and `~/Applications` when available, including one level of subdirectories. Per-association NSWorkspace lookup can find candidates outside that inventory. The System Settings shortcut opens the generic app.

[NSWorkspace](https://developer.apple.com/documentation/appkit/nsworkspace) · [Uniform Type Identifiers](https://developer.apple.com/documentation/uniformtypeidentifiers)

## Linux

- The adapter reads XDG MIME Apps files with user, system and desktop-specific precedence, along with desktop entries and `globs2`. XDG sets one shared default per MIME type or `x-scheme-handler/<scheme>` entry. Role-specific writes and verification are unsupported. An ambiguous extension can require supplying an explicit MIME type. Desktop IDs are case-sensitive.
- Direct writes require a regular user, a safe writable user config destination and an installed desktop entry associated with the MIME type. The preview names the destination under `XDG_CONFIG_HOME`, which can be a desktop-specific file. There is no generic XDG settings launcher.
- Under the destination's advisory lock, the adapter rechecks the old handler, MIME, affected keys and exact destination. It preserves ordered fallback handlers and edits the snapshot it validated. A final snapshot check before atomic replacement aborts on detected outside changes. The lock serializes cooperating OpenDefaults writers. Outside editors can still race with replacement after the final check.
- A fresh matching explicit default for the planned MIME yields `Verified`. A confirmed different explicit default yields `Conflict`. Missing or fallback-only observations yield `Unknown`. GIO and desktop-specific behavior require independent checks in a logged-in session.

[XDG MIME Apps specification](https://specifications.freedesktop.org/mime-apps-spec/latest/)

See [Implementation status](STATUS.md#verification) for achieved coverage and [Development and testing](DEVELOPMENT.md) for native acceptance steps.
