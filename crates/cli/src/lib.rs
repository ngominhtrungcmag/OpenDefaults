use std::{
    ffi::OsString,
    io::{self, BufRead, IsTerminal, Write},
};

use clap::{Parser, Subcommand};
use opendefaults_core::{
    ApplicationRef, AssociationKey, AssociationKind, CapabilityLevel, ChangeOutcome, ChangePlan,
    CoreError, DoctorReport, ObservedAssociation, OpenDefaultsService, PlatformAdapter,
};
#[cfg(target_os = "linux")]
use opendefaults_platform_linux::LinuxAdapter as NativeAdapter;
#[cfg(target_os = "macos")]
use opendefaults_platform_macos::MacOsAdapter as NativeAdapter;
#[cfg(target_os = "windows")]
use opendefaults_platform_windows::WindowsAdapter as NativeAdapter;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ExitCode {
    Success = 0,
    Failed = 1,
    InvalidInput = 2,
    Partial = 3,
    Unsupported = 4,
}

impl From<&CoreError> for ExitCode {
    fn from(error: &CoreError) -> Self {
        match error {
            CoreError::NotFound(_) | CoreError::PlatformError(_) => Self::Failed,
            CoreError::InvalidInput(_) | CoreError::Ambiguous(_) => Self::InvalidInput,
            CoreError::Unsupported(_) => Self::Unsupported,
        }
    }
}

impl From<&ChangeOutcome> for ExitCode {
    fn from(outcome: &ChangeOutcome) -> Self {
        match outcome {
            ChangeOutcome::Verified => Self::Success,
            ChangeOutcome::Failed => Self::Failed,
            ChangeOutcome::Requested
            | ChangeOutcome::PendingUser
            | ChangeOutcome::Conflict
            | ChangeOutcome::Unknown => Self::Partial,
            ChangeOutcome::Unsupported => Self::Unsupported,
        }
    }
}

#[derive(Parser)]
#[command(name = "opendefaults", version, about = "Inspect default applications")]
struct Cli {
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Discover installed applications.
    #[command(subcommand)]
    Apps(AppsCommand),
    /// Browse observed association defaults.
    #[command(subcommand)]
    Associations(AssociationsCommand),
    /// Show the default for an extension, content type, or URL scheme.
    Get {
        key: String,
        #[arg(long)]
        compatible: bool,
    },
    /// Change the default application or preview the change with --dry-run.
    Set {
        key: String,
        app: String,
        #[arg(long)]
        dry_run: bool,
        /// Confirm changes that affect multiple keys or require a guided system flow.
        #[arg(long)]
        yes: bool,
    },
    /// Inspect platform capabilities and discovery health.
    Doctor,
}

#[derive(Subcommand)]
enum AppsCommand {
    /// List installed applications.
    List {
        #[arg(long, value_name = "TEXT")]
        filter: Option<String>,
    },
}

#[derive(Subcommand)]
enum AssociationsCommand {
    /// List observed associations.
    List {
        #[arg(long, value_name = "CAT")]
        category: Option<String>,
        #[arg(long, value_name = "TEXT")]
        search: Option<String>,
    },
}

pub fn native_adapter() -> impl PlatformAdapter {
    NativeAdapter::new()
}

pub fn run<I, T, A>(
    args: I,
    adapter: impl FnOnce() -> A,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
    A: PlatformAdapter,
{
    let stdin = io::stdin();
    run_with_terminal_input(args, adapter, out, err, || {
        stdin.is_terminal().then(|| stdin.lock())
    })
}

fn run_with_terminal_input<I, T, A, B>(
    args: I,
    adapter: impl FnOnce() -> A,
    out: &mut dyn Write,
    err: &mut dyn Write,
    terminal_input: impl FnOnce() -> Option<B>,
) -> ExitCode
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
    A: PlatformAdapter,
    B: BufRead,
{
    let cli = match Cli::try_parse_from(args) {
        Ok(cli) => cli,
        Err(error) => {
            let (result, code) = if error.use_stderr() {
                (write!(err, "{error}"), ExitCode::InvalidInput)
            } else {
                (write!(out, "{error}"), ExitCode::Success)
            };
            return match result {
                Ok(()) => code,
                Err(_) => ExitCode::Failed,
            };
        }
    };
    let service = OpenDefaultsService::new(adapter());
    let json = cli.json;
    match execute(&service, cli, out, err, terminal_input) {
        Ok(code) => code,
        Err(error) => {
            let result = if json {
                writeln!(err, "{}", serde_json::json!({ "error": error.to_string() }))
            } else {
                writeln!(err, "error: {error}")
            };
            match result {
                Ok(()) => ExitCode::from(&error),
                Err(_) => ExitCode::Failed,
            }
        }
    }
}

#[derive(Serialize)]
struct GetOutput {
    #[serde(flatten)]
    association: ObservedAssociation,
    #[serde(skip_serializing_if = "Option::is_none")]
    compatible_apps: Option<Vec<ApplicationRef>>,
}

fn execute<B: BufRead>(
    service: &OpenDefaultsService<impl PlatformAdapter>,
    cli: Cli,
    out: &mut dyn Write,
    err: &mut dyn Write,
    terminal_input: impl FnOnce() -> Option<B>,
) -> Result<ExitCode, CoreError> {
    let json = cli.json;
    match cli.command {
        Command::Apps(AppsCommand::List { filter }) => {
            let apps = service.list_apps(filter.as_deref())?;
            render(out, json, &apps, |out| {
                writeln!(out, "Application\tNative ID")?;
                for app in &apps {
                    writeln!(out, "{}\t{}", app.name, app.native_id)?;
                }
                Ok(())
            })?;
        }
        Command::Associations(AssociationsCommand::List { category, search }) => {
            let associations = service.list_associations(category.as_deref(), search.as_deref())?;
            render(out, json, &associations, |out| {
                writeln!(out, "Association\tDefault application")?;
                for association in &associations {
                    print_association(out, association)?;
                }
                Ok(())
            })?;
        }
        Command::Get { key, compatible } => {
            let key = AssociationKey::parse(key)?;
            let output = GetOutput {
                association: service.get_default(&key)?,
                compatible_apps: compatible
                    .then(|| service.compatible_apps(&key))
                    .transpose()?,
            };
            render(out, json, &output, |out| {
                print_association(out, &output.association)?;
                if let Some(apps) = &output.compatible_apps {
                    writeln!(out, "Compatible applications")?;
                    if apps.is_empty() {
                        writeln!(out, "  None found")?;
                    }
                    for app in apps {
                        writeln!(out, "  {} ({})", app.name, app.native_id)?;
                    }
                }
                Ok(())
            })?;
        }
        Command::Set {
            key,
            app,
            dry_run: true,
            ..
        } => {
            let key = AssociationKey::parse(key)?;
            let plan = service.apply_change_dry_run_only(&key, &app)?;
            render(out, json, &plan, |out| print_plan(out, &plan, "Dry run"))?;
        }
        Command::Set {
            key,
            app,
            dry_run: false,
            yes,
        } => {
            let key = AssociationKey::parse(key)?;
            let plan = service.plan_change(&key, &app)?;
            let requires_confirmation = plan.native_affected_keys.len() > 1
                || plan.capability.write == CapabilityLevel::GuidedWrite;
            if !yes
                && plan.capability.write != CapabilityLevel::Unsupported
                && requires_confirmation
            {
                confirm_change(&plan, json, out, err, terminal_input())?;
            } else if requires_confirmation || !plan.warnings.is_empty() {
                let preview: &mut dyn Write = if json { err } else { &mut *out };
                print_plan(preview, &plan, "Preview")
                    .and_then(|()| preview.flush())
                    .map_err(|error| CoreError::PlatformError(error.to_string()))?;
            }
            let result = service.apply_change(&plan)?;
            render(out, json, &result, |out| {
                write!(out, "{:?}", result.outcome)?;
                if let Some(error) = &result.error {
                    write!(out, " — {error}")?;
                }
                writeln!(out)
            })?;
            return Ok(ExitCode::from(&result.outcome));
        }
        Command::Doctor => {
            let report = service.doctor()?;
            render(out, json, &report, |out| print_doctor(out, &report))?;
        }
    }
    Ok(ExitCode::Success)
}

fn confirm_change(
    plan: &ChangePlan,
    json: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
    terminal_input: Option<impl BufRead>,
) -> Result<(), CoreError> {
    if json && terminal_input.is_some() {
        render(err, false, plan, |err| print_plan(err, plan, "Preview"))?;
    } else {
        render(out, json, plan, |out| print_plan(out, plan, "Preview"))?;
    }
    let Some(mut input) = terminal_input else {
        return Err(CoreError::InvalidInput(
            "Change affects multiple keys or requires guided confirmation; re-run with --yes after reviewing --dry-run".into(),
        ));
    };
    let mut answer = String::new();
    out.flush()
        .and_then(|()| write!(err, "Proceed with this change? [y/N] "))
        .and_then(|()| err.flush())
        .and_then(|()| input.read_line(&mut answer))
        .map_err(|error| CoreError::PlatformError(error.to_string()))?;
    if answer.trim().eq_ignore_ascii_case("y") || answer.trim().eq_ignore_ascii_case("yes") {
        Ok(())
    } else {
        Err(CoreError::InvalidInput("Change was not confirmed".into()))
    }
}

fn render(
    out: &mut dyn Write,
    json: bool,
    value: &impl Serialize,
    human: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<(), CoreError> {
    let result = if json {
        serde_json::to_writer_pretty(&mut *out, value)
            .map_err(|error| CoreError::PlatformError(error.to_string()))?;
        writeln!(out)
    } else {
        human(out)
    };
    result.map_err(|error| CoreError::PlatformError(error.to_string()))
}

fn display_key(key: &AssociationKey) -> String {
    match key.kind {
        AssociationKind::Extension => format!(".{}", key.value),
        AssociationKind::Protocol => format!("{}:", key.value),
        AssociationKind::ContentType => key.value.clone(),
    }
}

fn handler_name(association: &ObservedAssociation) -> &str {
    association
        .handler
        .as_ref()
        .map_or("No observed default", |app| &app.name)
}

fn print_association(out: &mut dyn Write, association: &ObservedAssociation) -> io::Result<()> {
    writeln!(
        out,
        "{}\t{}",
        display_key(&association.key),
        handler_name(association)
    )
}

fn print_plan(out: &mut dyn Write, plan: &ChangePlan, heading: &str) -> io::Result<()> {
    writeln!(out, "{heading} for {}", display_key(&plan.key))?;
    if let Some(before) = &plan.observed_before {
        writeln!(out, "Current default: {}", handler_name(before))?;
    }
    writeln!(
        out,
        "Proposed default: {} ({})",
        plan.desired_handler.name, plan.desired_handler.native_id
    )?;
    writeln!(out, "Write capability: {:?}", plan.capability.write)?;
    if let Some(notes) = &plan.capability.notes {
        writeln!(out, "{notes}")?;
    }
    if !plan.native_affected_keys.is_empty() {
        writeln!(
            out,
            "Affected keys: {}",
            plan.native_affected_keys.join(", ")
        )?;
    }
    for warning in &plan.warnings {
        writeln!(out, "Warning: {warning}")?;
    }
    Ok(())
}

fn print_doctor(out: &mut dyn Write, report: &DoctorReport) -> io::Result<()> {
    writeln!(out, "Platform: {:?} {}", report.platform, report.os_version)?;
    let capabilities = &report.capabilities;
    writeln!(out, "Application discovery: {}", capabilities.discovery)?;
    for (name, capability) in [
        ("File associations", &capabilities.file_associations),
        ("Protocol handlers", &capabilities.protocol_handlers),
    ] {
        writeln!(
            out,
            "{name}: read={}, write={:?}",
            capability.read, capability.write
        )?;
        if let Some(notes) = &capability.notes {
            writeln!(out, "  {notes}")?;
        }
    }
    for note in &capabilities.notes {
        writeln!(out, "{note}")?;
    }
    for check in &report.checks {
        let status = if check.ok { "OK" } else { "Failed" };
        writeln!(out, "[{status}] {}: {}", check.name, check.detail)?;
    }
    for warning in &report.warnings {
        writeln!(out, "Warning: {warning}")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use opendefaults_core::{mock::MockPlatformAdapter, ChangeResult};

    fn app(alias: &str, name: &str) -> ApplicationRef {
        ApplicationRef {
            portable_alias: Some(alias.into()),
            native_id: format!("{alias}.desktop"),
            name: name.into(),
            executable_path: None,
            version: None,
            available: true,
            supported_types: vec!["md".into()],
        }
    }

    fn adapter() -> MockPlatformAdapter {
        let vscode = app("vscode", "Visual Studio Code");
        let association =
            MockPlatformAdapter::association(AssociationKey::extension("md"), Some(vscode.clone()));
        MockPlatformAdapter::new()
            .with_app(vscode)
            .with_app(app("other", "Other Editor"))
            .with_association(ObservedAssociation {
                category: Some("Documents".into()),
                description: Some("Markdown".into()),
                native_type: Some("text/markdown".into()),
                ..association
            })
    }

    fn command(args: &[&str]) -> (ExitCode, String, String) {
        command_with(adapter, args)
    }

    fn command_with<A: PlatformAdapter>(
        adapter: impl FnOnce() -> A,
        args: &[&str],
    ) -> (ExitCode, String, String) {
        command_with_input(adapter, args, None)
    }

    fn command_with_input<A: PlatformAdapter>(
        adapter: impl FnOnce() -> A,
        args: &[&str],
        terminal_input: Option<&[u8]>,
    ) -> (ExitCode, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = run_with_terminal_input(
            std::iter::once("opendefaults").chain(args.iter().copied()),
            adapter,
            &mut out,
            &mut err,
            || terminal_input,
        );
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    fn json(output: &str) -> serde_json::Value {
        serde_json::from_str(output).unwrap()
    }

    fn writable_adapter(write: CapabilityLevel, affected_keys: &[&str]) -> MockPlatformAdapter {
        let adapter = adapter();
        let mut capabilities = adapter.capabilities().unwrap();
        capabilities.file_associations.write = write;
        adapter.with_capabilities(capabilities).with_plan_details(
            affected_keys.iter().map(|key| (*key).into()).collect(),
            vec!["Review all affected extensions".into()],
        )
    }

    #[test]
    fn apps_list_json() {
        let (code, out, err) = command(&["--json", "apps", "list", "--filter", "vscode"]);
        assert_eq!(code, ExitCode::Success);
        let output = json(&out);
        assert_eq!(output.as_array().unwrap().len(), 1);
        assert_eq!(output[0]["name"], "Visual Studio Code");
        assert!(err.is_empty());
    }

    #[test]
    fn associations_list_filters_by_category_and_search() {
        for (category, search, matches) in [
            ("documents", "markdown", true),
            ("archives", "markdown", false),
            ("documents", "zip", false),
        ] {
            let (code, out, _) = command(&[
                "associations",
                "list",
                "--category",
                category,
                "--search",
                search,
            ]);
            assert_eq!(code, ExitCode::Success);
            assert_eq!(out.contains(".md\tVisual Studio Code"), matches);
        }
    }

    #[test]
    fn get_with_compatible_json() {
        let (code, out, _) = command(&["get", ".md", "--compatible", "--json"]);
        assert_eq!(code, ExitCode::Success);
        let output = json(&out);
        assert_eq!(output["key"]["value"], "md");
        assert_eq!(output["handler"]["name"], "Visual Studio Code");
        assert_eq!(output["compatible_apps"][1]["name"], "Other Editor");

        let (code, out, _) = command(&["get", ".md", "--compatible"]);
        assert_eq!(code, ExitCode::Success);
        assert!(out.contains("Other Editor"));
    }

    #[test]
    fn set_dry_run_prints_affected_keys_and_warnings_without_applying() {
        let (code, out, err) = command_with(
            || {
                writable_adapter(CapabilityLevel::DirectWrite, &["md", "markdown"])
                    .with_apply_handler(|_| panic!("dry run must not apply"))
            },
            &["set", ".md", "vscode", "--dry-run", "--yes", "--json"],
        );
        assert_eq!(code, ExitCode::Success);
        assert!(err.is_empty());
        let plan: ChangePlan = serde_json::from_str(&out).unwrap();
        assert_eq!(plan.key, AssociationKey::extension("md"));
        assert_eq!(
            plan.desired_handler.portable_alias.as_deref(),
            Some("vscode")
        );
        assert_eq!(plan.observed_before.unwrap().key, plan.key);
        assert_eq!(plan.native_affected_keys, ["md", "markdown"]);
        assert_eq!(plan.warnings, ["Review all affected extensions"]);
    }

    #[test]
    fn set_requires_confirmation_for_shared_keys_or_guided_write_without_tty() {
        for (write, affected_keys) in [
            (CapabilityLevel::DirectWrite, &["md", "markdown"][..]),
            (CapabilityLevel::GuidedWrite, &["md"][..]),
        ] {
            let (code, out, err) = command_with(
                || {
                    writable_adapter(write, affected_keys)
                        .with_apply_handler(|_| panic!("unconfirmed plans must not apply"))
                },
                &["set", ".md", "other"],
            );
            assert_eq!(code, ExitCode::InvalidInput);
            assert!(out.contains(&format!("Affected keys: {}", affected_keys.join(", "))));
            assert!(out.contains("Warning: Review all affected extensions"));
            assert!(err.contains("--yes"));
        }
    }

    #[test]
    fn set_with_yes_applies_and_maps_outcomes() {
        for (outcome, expected) in [
            (ChangeOutcome::Verified, ExitCode::Success),
            (ChangeOutcome::PendingUser, ExitCode::Partial),
            (ChangeOutcome::Conflict, ExitCode::Partial),
            (ChangeOutcome::Unsupported, ExitCode::Unsupported),
            (ChangeOutcome::Failed, ExitCode::Failed),
        ] {
            let adapter_outcome = outcome.clone();
            let (code, out, err) = command_with(
                || {
                    writable_adapter(CapabilityLevel::GuidedWrite, &["md"]).with_apply_handler(
                        move |plan| {
                            assert_eq!(plan.desired_handler.native_id, "other.desktop");
                            Ok(ChangeResult {
                                outcome: adapter_outcome.clone(),
                                observed_after: None,
                                error: None,
                            })
                        },
                    )
                },
                &["set", ".md", "other", "--yes", "--json"],
            );
            assert_eq!(code, expected);
            assert_eq!(
                serde_json::from_str::<ChangeResult>(&out).unwrap().outcome,
                outcome
            );
            assert!(err.contains("Affected keys: md"));
            assert!(err.contains("Warning: Review all affected extensions"));
            assert!(!err.contains("[y/N]"));
        }
    }

    #[test]
    fn set_with_yes_previews_shared_keys_in_human_output() {
        let (code, out, err) = command_with(
            || {
                writable_adapter(CapabilityLevel::DirectWrite, &["md", "markdown"])
                    .with_plan_details(vec!["md".into(), "markdown".into()], vec![])
                    .with_apply_handler(|_| {
                        Ok(ChangeResult {
                            outcome: ChangeOutcome::Verified,
                            observed_after: None,
                            error: None,
                        })
                    })
            },
            &["set", ".md", "other", "--yes"],
        );
        assert_eq!(code, ExitCode::Success);
        assert!(out.ends_with("Affected keys: md, markdown\nVerified\n"));
        assert!(err.is_empty());
    }

    #[test]
    fn set_with_yes_previews_single_key_for_guided_write_without_warnings() {
        let (code, out, err) = command_with(
            || {
                writable_adapter(CapabilityLevel::GuidedWrite, &["md"])
                    .with_plan_details(vec!["md".into()], vec![])
                    .with_apply_handler(|_| {
                        Ok(ChangeResult {
                            outcome: ChangeOutcome::PendingUser,
                            observed_after: None,
                            error: None,
                        })
                    })
            },
            &["set", ".md", "other", "--yes"],
        );
        assert_eq!(code, ExitCode::Partial);
        assert!(out.ends_with("Affected keys: md\nPendingUser\n"));
        assert!(err.is_empty());
    }

    #[test]
    fn set_on_tty_requires_an_explicit_yes_and_keeps_json_parseable() {
        for (answer, expected) in [
            (&b"y\n"[..], ExitCode::Partial),
            (&b"\n"[..], ExitCode::InvalidInput),
            (&b""[..], ExitCode::InvalidInput),
        ] {
            let (code, out, err) = command_with_input(
                || {
                    writable_adapter(CapabilityLevel::GuidedWrite, &["md"]).with_apply_handler(
                        move |_| {
                            assert_eq!(expected, ExitCode::Partial);
                            Ok(ChangeResult {
                                outcome: ChangeOutcome::PendingUser,
                                observed_after: None,
                                error: None,
                            })
                        },
                    )
                },
                &["set", ".md", "other", "--json"],
                Some(answer),
            );
            assert_eq!(code, expected);
            assert!(err.contains("Affected keys: md"));
            assert!(err.contains("Warning: Review all affected extensions"));
            assert!(err.contains("[y/N]"));
            if code == ExitCode::Partial {
                assert_eq!(
                    serde_json::from_str::<ChangeResult>(&out).unwrap().outcome,
                    ChangeOutcome::PendingUser
                );
            } else {
                assert!(out.is_empty());
            }
        }
    }

    #[test]
    fn set_without_yes_reports_unsupported_for_shared_keys() {
        let (code, out, err) = command_with(
            || {
                writable_adapter(CapabilityLevel::Unsupported, &["jpg", "jpeg"])
                    .with_app(app("preview", "Preview"))
                    .with_association(MockPlatformAdapter::association(
                        AssociationKey::extension("jpg"),
                        None,
                    ))
            },
            &["set", ".jpg", "preview"],
        );
        assert_eq!(code, ExitCode::Unsupported);
        assert!(out.contains("Affected keys: jpg, jpeg"));
        assert!(out.contains("Warning: Review all affected extensions"));
        assert!(err.is_empty());
    }

    #[test]
    fn set_without_dry_run_reports_unsupported() {
        let (code, out, err) = command(&["set", ".md", "vscode", "--json"]);
        assert_eq!(code, ExitCode::Unsupported);
        let result: ChangeResult = serde_json::from_str(&out).unwrap();
        assert_eq!(result.outcome, ChangeOutcome::Unsupported);
        assert_eq!(
            result.error.as_deref(),
            Some("Changing this association is not supported on this platform")
        );
        assert!(err.is_empty());
    }

    #[test]
    fn invalid_key_is_exit_two() {
        let (code, out, err) = command(&["get", "bad value"]);
        assert_eq!(code, ExitCode::InvalidInput);
        assert!(out.is_empty());
        assert!(err.contains("invalid input"));
    }

    #[test]
    fn clap_help_and_argument_errors_use_the_expected_streams() {
        let (code, out, err) = command_with(
            || -> MockPlatformAdapter { panic!("help needs no adapter") },
            &["--help"],
        );
        assert_eq!(code, ExitCode::Success);
        assert!(out.contains("Usage:"));
        assert!(err.is_empty());
        let (code, out, err) = command_with(
            || -> MockPlatformAdapter { panic!("invalid arguments need no adapter") },
            &["get"],
        );
        assert_eq!(code, ExitCode::InvalidInput);
        assert!(out.is_empty());
        assert!(err.contains("<KEY>"));
    }

    #[test]
    fn doctor_json() {
        let (code, out, err) = command(&["doctor", "--json"]);
        assert_eq!(code, ExitCode::Success);
        let report: DoctorReport = serde_json::from_str(&out).unwrap();
        assert_eq!(report.os_version, "fixture");
        assert!(report.capabilities.discovery);
        assert!(err.is_empty());
    }
}
