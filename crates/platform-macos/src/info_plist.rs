use std::collections::BTreeSet;
use std::io::{Read, Seek};
use std::path::Path;

use opendefaults_core::{infer_portable_alias, ApplicationRef, AssociationKind, CoreError};
use plist::{Dictionary, Value};

use crate::typed_key;

pub(crate) fn parse_info_plist(
    reader: impl Read + Seek,
    bundle: &Path,
) -> Result<ApplicationRef, CoreError> {
    let value = Value::from_reader(reader)
        .map_err(|_| CoreError::PlatformError("could not parse application Info.plist".into()))?;
    let info = value.as_dictionary().ok_or_else(|| {
        CoreError::PlatformError("application Info.plist must contain a dictionary".into())
    })?;
    let native_id = string(info, "CFBundleIdentifier")
        .filter(|id| {
            id.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
        })
        .ok_or_else(|| {
            CoreError::PlatformError("application has no valid bundle identifier".into())
        })?;
    let name = string(info, "CFBundleDisplayName")
        .or_else(|| string(info, "CFBundleName"))
        .or_else(|| bundle.file_stem().and_then(|stem| stem.to_str()))
        .unwrap_or(native_id);
    let executable_path = string(info, "CFBundleExecutable")
        .filter(|name| !name.contains(['/', '\\', '\0']) && !matches!(*name, "." | ".."))
        .and_then(|name| {
            bundle
                .join("Contents/MacOS")
                .join(name)
                .to_str()
                .map(str::to_owned)
        });

    let mut supported_types = BTreeSet::new();
    for document in dictionaries(info, "CFBundleDocumentTypes") {
        if string(document, "CFBundleTypeRole")
            .is_some_and(|role| role.eq_ignore_ascii_case("None"))
        {
            continue;
        }
        add_types(
            &mut supported_types,
            document.get("LSItemContentTypes"),
            AssociationKind::ContentType,
        );
        add_types(
            &mut supported_types,
            document.get("CFBundleTypeExtensions"),
            AssociationKind::Extension,
        );
    }
    for field in ["UTExportedTypeDeclarations", "UTImportedTypeDeclarations"] {
        for declaration in dictionaries(info, field) {
            add_types(
                &mut supported_types,
                declaration.get("UTTypeIdentifier"),
                AssociationKind::ContentType,
            );
            let extensions = declaration
                .get("UTTypeTagSpecification")
                .and_then(Value::as_dictionary)
                .and_then(|tags| tags.get("public.filename-extension"));
            add_types(&mut supported_types, extensions, AssociationKind::Extension);
        }
    }
    for url_type in dictionaries(info, "CFBundleURLTypes") {
        add_types(
            &mut supported_types,
            url_type.get("CFBundleURLSchemes"),
            AssociationKind::Protocol,
        );
    }

    Ok(ApplicationRef {
        portable_alias: infer_portable_alias(native_id, name).map(str::to_owned),
        native_id: native_id.into(),
        name: name.into(),
        executable_path,
        version: string(info, "CFBundleShortVersionString")
            .or_else(|| string(info, "CFBundleVersion"))
            .map(str::to_owned),
        available: true,
        supported_types: supported_types.into_iter().collect(),
    })
}

fn string<'a>(info: &'a Dictionary, field: &str) -> Option<&'a str> {
    info.get(field)
        .and_then(Value::as_string)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn dictionaries<'a>(info: &'a Dictionary, field: &str) -> impl Iterator<Item = &'a Dictionary> {
    info.get(field)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_dictionary)
}

fn add_types(types: &mut BTreeSet<String>, value: Option<&Value>, kind: AssociationKind) {
    let Some(value) = value else { return };
    let values = value
        .as_array()
        .map_or(std::slice::from_ref(value), Vec::as_slice);
    for value in values.iter().filter_map(Value::as_string) {
        if let Ok(key) = typed_key(&kind, value) {
            types.insert(match kind {
                AssociationKind::Protocol => format!("scheme:{}", key.value),
                _ => key.value,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::parse_info_plist;
    use std::io::Cursor;
    use std::path::Path;

    const CODE_PLIST: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>com.microsoft.VSCode</string>
  <key>CFBundleDisplayName</key><string>Visual Studio Code</string>
  <key>CFBundleName</key><string>Code</string>
  <key>CFBundleExecutable</key><string>Electron</string>
  <key>CFBundleShortVersionString</key><string>1.100.0</string>
  <key>CFBundleVersion</key><string>100</string>
  <key>CFBundleDocumentTypes</key><array>
    <dict>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSItemContentTypes</key><array><string>Public.Plain-Text</string></array>
      <key>CFBundleTypeExtensions</key><array><string>.MD</string><string>*</string></array>
    </dict>
    <dict>
      <key>CFBundleTypeRole</key><string>None</string>
      <key>CFBundleTypeExtensions</key><array><string>ignored</string></array>
    </dict>
  </array>
  <key>UTExportedTypeDeclarations</key><array><dict>
    <key>UTTypeIdentifier</key><string>com.microsoft.vscode-workspace</string>
    <key>UTTypeTagSpecification</key><dict>
      <key>public.filename-extension</key><string>code-workspace</string>
    </dict>
  </dict></array>
  <key>UTImportedTypeDeclarations</key><array><dict>
    <key>UTTypeIdentifier</key><string>net.daringfireball.markdown</string>
    <key>UTTypeTagSpecification</key><dict>
      <key>public.filename-extension</key><array><string>md</string><string>Markdown</string></array>
    </dict>
  </dict></array>
  <key>CFBundleURLTypes</key><array><dict>
    <key>CFBundleURLSchemes</key><array><string>VSCode</string><string>1invalid</string></array>
  </dict></array>
</dict></plist>"#;

    #[test]
    fn reads_application_metadata_from_xml_and_binary() {
        let mut binary = Vec::new();
        plist::Value::from_reader_xml(CODE_PLIST)
            .unwrap()
            .to_writer_binary(&mut binary)
            .unwrap();
        let bundle = Path::new("Visual Studio Code.app");
        for bytes in [CODE_PLIST, binary.as_slice()] {
            let app = parse_info_plist(Cursor::new(bytes), bundle).unwrap();
            assert_eq!(app.native_id, "com.microsoft.VSCode");
            assert_eq!(app.portable_alias.as_deref(), Some("vscode"));
            assert_eq!(app.name, "Visual Studio Code");
            assert_eq!(app.version.as_deref(), Some("1.100.0"));
            assert_eq!(
                Path::new(app.executable_path.as_deref().unwrap()),
                bundle.join("Contents/MacOS/Electron")
            );
            assert!(app.available);
            assert_eq!(
                app.supported_types,
                [
                    "code-workspace",
                    "com.microsoft.vscode-workspace",
                    "markdown",
                    "md",
                    "net.daringfireball.markdown",
                    "public.plain-text",
                    "scheme:vscode",
                ]
            );
        }
    }

    #[test]
    fn falls_back_to_bundle_name_and_build_version() {
        let bytes = br#"<plist version="1.0"><dict>
            <key>CFBundleIdentifier</key><string>org.example.Editor</string>
            <key>CFBundleName</key><string>Editor</string>
            <key>CFBundleVersion</key><string>7</string>
            <key>CFBundleExecutable</key><string>../outside</string>
        </dict></plist>"#;
        let app = parse_info_plist(Cursor::new(bytes), Path::new("Example.app")).unwrap();
        assert_eq!(app.name, "Editor");
        assert_eq!(app.version.as_deref(), Some("7"));
        assert!(app.executable_path.is_none());
    }

    #[test]
    fn rejects_empty_plists_without_an_application_identity() {
        for bytes in [b"".as_slice(), b"<plist><dict/></plist>"] {
            assert!(parse_info_plist(Cursor::new(bytes), Path::new("Empty.app")).is_err());
        }
    }
}
