//! Grouped help is derived from Clap command metadata, never a second parser.
use clap::{Arg, ArgAction, Command, CommandFactory, FromArgMatches};
use crate::{Cli, presentation::{self, Color}};

fn group(name: &str) -> usize {
    match name {
        "ls"|"info"|"inspect"|"project"|"workspace"|"run"|"exec" => 0,
        "env"|"inventory"|"vault"|"toolchain"|"catalog" => 1,
        "cache"|"storage" => 2,
        "status"|"doctor"|"logs"|"gpu" => 3,
        _ => 4,
    }
}
fn command_order(name: &str) -> usize {
    match name {
        "ls" => 0, "info" => 1, "inspect" => 2, "project" => 3, "workspace" => 4, "run" => 5, "exec" => 6,
        "env" => 10, "inventory" => 11, "vault" => 12, "toolchain" => 13, "catalog" => 14,
        "cache" => 20, "storage" => 21,
        "status" => 30, "logs" => 31, "gpu" => 32, "doctor" => 33,
        "setup" => 40, "repair" => 41, "migrate" => 42, "agent" => 43, "ps" => 44,
        _ => 99,
    }
}
pub fn command() -> Command {
    let mut cmd=Cli::command().color(clap::ColorChoice::Never);
    cmd.build();
    let mut subcommands: Vec<_> = cmd.get_subcommands().filter(|s|!s.is_hide_set()).collect();
    subcommands.sort_by_key(|s| command_order(s.get_name()));

    let mut groups: [Vec<String>;5]=Default::default();
    for sub in subcommands {
        let aliases=sub.get_visible_aliases().collect::<Vec<_>>();
        let alias=if aliases.is_empty() { String::new() } else { format!(" [aliases: {}]",aliases.join(", ")) };
        let name = sub.get_name();
        let about = sub.get_about().map(|s|s.to_string()).unwrap_or_default();
        let name_col = format!("{name}{alias}");
        if name_col.len() <= 12 {
            groups[group(name)].push(format!("  {:<12} {}\n", name_col, about));
        } else {
            groups[group(name)].push(format!("  {name_col}\n               {}\n", about));
        }
    }
    let names=["PROJECTS & EXECUTION","ENVIRONMENTS & RUNTIMES","STORAGE & CACHES","DIAGNOSTICS","SYSTEM & ADVANCED"];
    let mut template="{about-with-newline}\n{usage-heading} {usage}\n\n".to_string();
    for (name,lines) in names.iter().zip(groups) { template.push_str(&format!("{name}:\n{}\n",lines.concat())); }
    template.push_str("Options:\n{options}\n{after-help}\n");
    cmd.help_template(template)
}

// When Clap returns early for help/version/errors, recover presentation flags
// with Clap itself. Help becomes an inert global flag for this policy-only pass;
// no dispatch, required-value workaround, or native execution uses its matches.
fn policy_probe(cmd: Command) -> Command {
    cmd.disable_help_flag(true).disable_version_flag(true).disable_help_subcommand(true)
        .ignore_errors(true).mut_subcommands(policy_probe)
}
pub fn parse() -> Cli {
    let args:Vec<_>=std::env::args_os().collect();
    // Build grouped presentation only when root help is actually requested.
    let mut cmd=Cli::command().color(clap::ColorChoice::Never);
    match cmd.try_get_matches_from_mut(args.clone()) {
        Ok(matches) => {
            let cli=Cli::from_arg_matches(&matches).unwrap_or_else(|e|e.exit());
            presentation::init(cli.color,cli.no_color,cli.ascii,cli.json);cli
        }
        Err(error) => {
            if error.kind()==clap::error::ErrorKind::DisplayVersion {
                print!("{}",error.render());std::process::exit(error.exit_code());
            }
            let probe=policy_probe(Cli::command())
                .arg(Arg::new("presentation_help").long("help").short('h').global(true).action(ArgAction::SetTrue))
                .arg(Arg::new("presentation_version").long("version").short('V').global(true).action(ArgAction::SetTrue))
                .try_get_matches_from(args).ok();
            let color=probe.as_ref().and_then(|m|m.get_one::<Color>("color")).copied().unwrap_or_default();
            let flag=|name|probe.as_ref().is_some_and(|m|m.get_flag(name));
            presentation::init(color,flag("no_color"),flag("ascii"),flag("json"));
            let original=error.render().to_string();
            let root_help=error.kind()==clap::error::ErrorKind::DisplayHelp
                && cmd.get_about().is_some_and(|about|original.starts_with(&about.to_string()));
            let message=if root_help { command().render_help().to_string() } else { original };
            presentation::clap_message(&message,error.use_stderr());
            std::process::exit(error.exit_code());
        }
    }
}

#[cfg(test)] mod tests {
    use super::*;
    use clap::Parser;
    #[test] fn grouped_help_keeps_commands_aliases_and_examples() {
        let mut cmd=command();let text=cmd.render_help().to_string();
        for sub in Cli::command().get_subcommands() { assert!(text.contains(sub.get_name()),"{} absent",sub.get_name()); }
        for heading in ["PROJECTS & EXECUTION:","ENVIRONMENTS & RUNTIMES:","STORAGE & CACHES:","DIAGNOSTICS:","SYSTEM & ADVANCED:"] { assert!(text.contains(heading)); }
        assert!(text.contains("aliases: tools"));assert!(text.contains("ulvo run -- python script.py"));
        assert!(cmd.try_get_matches_from(["ulvo","--no-color","env","status","project space Ω"]).is_ok());
    }
    #[test] fn presentation_options_do_not_consume_child_arguments() {
        let cli=Cli::try_parse_from(["ulvo","--no-color","--color=always","run","--","python","--color=never","--no-color"]).unwrap();
        if let Some(crate::Commands::Run{command,..})=cli.command { assert_eq!(command,["python","--color=never","--no-color"]); } else { panic!("run expected"); }
        let matches=policy_probe(Cli::command()).arg(Arg::new("presentation_help").long("help").short('h').global(true).action(ArgAction::SetTrue))
            .try_get_matches_from(["ulvo","env","--help","--no-color"]).unwrap();
        assert!(matches.get_flag("no_color"));
    }
}
