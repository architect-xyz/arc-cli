//! `arc tools` and `arc connect`: the setup for every tool in the connect guide.

use crate::config::Settings;
use crate::harness::{self, Dialect, Kind};
use crate::ui::{interactive, table};
use anyhow::{Result, bail};
use console::style;
use dialoguer::{FuzzySelect, theme::ColorfulTheme};

/// Every tool in the connect guide and how to use it.
pub fn tools(json: bool) -> Result<()> {
    let rows: Vec<_> = harness::all()
        .iter()
        .map(|t| {
            let how = match t.kind {
                Kind::Launch => format!("arc {}", t.program.unwrap_or(t.id)),
                Kind::LaunchAfterSetup => {
                    format!("arc {}  (setup first)", t.program.unwrap_or(t.id))
                }
                Kind::App => format!("paste values: arc connect {}", t.id),
                Kind::Library => "arc exec -- <cmd>".to_string(),
            };
            let kind = match t.kind {
                Kind::Launch | Kind::LaunchAfterSetup => "terminal",
                Kind::App => "app",
                Kind::Library => "library",
            };
            let speaks = if t.dialect == Dialect::Anthropic {
                "anthropic"
            } else {
                "openai"
            };
            (t.id, t.name, kind, speaks, how)
        })
        .collect();
    if json {
        let out: Vec<_> = rows
            .iter()
            .map(|(id, name, kind, speaks, how)| {
                serde_json::json!({ "id": id, "name": name, "kind": kind, "api": speaks, "use": how })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&out)?);
        return Ok(());
    }
    let cells: Vec<Vec<String>> = rows
        .into_iter()
        .map(|(id, name, kind, speaks, how)| {
            vec![id.into(), name.into(), kind.into(), speaks.into(), how]
        })
        .collect();
    println!("{}", table(&["id", "name", "type", "api", "use"], &cells));
    Ok(())
}

/// Prints the setup for a tool: what to install, what to paste, what to run.
/// Nothing printed holds the key.
pub fn connect(
    settings: &Settings,
    tool: Option<String>,
    model: Option<String>,
    cap: Option<f64>,
    filter: Option<Vec<String>>,
) -> Result<()> {
    let tool = match tool {
        Some(name) => crate::launch::find_tool(&name)?,
        None if interactive() => {
            let all = harness::all();
            let labels: Vec<String> = all
                .iter()
                .map(|t| format!("{:<18} {}", t.name, t.id))
                .collect();
            let Some(i) = FuzzySelect::with_theme(&ColorfulTheme::default())
                .with_prompt("Which tool? (type to filter)")
                .items(&labels)
                .interact_opt()?
            else {
                return Ok(());
            };
            all[i]
        }
        None => bail!("name a tool; `arc tools` lists them"),
    };
    let models = crate::launch::Models::resolve(settings, tool, model.as_deref(), None)?;
    let filter = settings.model_filter(filter.as_deref())?;
    let project = crate::record::link::resolve(settings, None)?;
    let launch = harness::Launch {
        base_url: &settings.base_url,
        api_key: "",
        model: &models.main,
        subagent_model: models.subagent.as_deref(),
        auto_mode_model: models.auto_mode.as_deref(),
        cap_usd: cap.or(settings.config.cap_usd),
        filter: filter.as_deref(),
        ttft_ms: settings.config.ttft_ms,
        rules: settings.config.rules.as_deref(),
        tag: project.as_ref().map(|link| link.tag.as_str()),
        context_tokens: settings.config.context_tokens,
        output_tokens: None,
        effort: settings.config.effort.as_deref(),
        catalog: &[],
        long_context: &[],
        claude_home: None,
        claude_start: Default::default(),
        add_mcp: false,
    };
    let guide = tool.guide(&launch);
    println!("{}", style(tool.name).bold().color256(crate::ui::BLUE));
    if let Some(install) = &guide.install {
        println!("\n{}\n{}", style("Install").bold(), indent(install));
    }
    if !guide.fields.is_empty() {
        println!("\n{}", style("Settings").bold());
        let rows: Vec<Vec<String>> = guide
            .fields
            .iter()
            .map(|f| vec![f.label.clone(), f.value.clone()])
            .collect();
        println!("{}", table(&["field", "value"], &rows));
    }
    for snippet in &guide.snippets {
        println!("\n{}", style(&snippet.label).bold());
        println!("{}", indent(&snippet.code));
    }
    for note in &guide.notes {
        println!("\n{} {note}", style("•").dim());
    }
    if tool.program.is_some() {
        println!(
            "\n{}",
            style(format!(
                "Or skip all of this: `arc {}`",
                tool.program.unwrap_or(tool.id)
            ))
            .dim()
        );
    }
    Ok(())
}

fn indent(text: &str) -> String {
    text.lines()
        .map(|l| format!("  {l}"))
        .collect::<Vec<_>>()
        .join("\n")
}
