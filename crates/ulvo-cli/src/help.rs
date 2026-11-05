//! Grouped help is derived from Clap command metadata, never a second parser.
use clap::{Arg, ArgAction, Command, CommandFactory, FromArgMatches};
use crate::{Cli, presentation::{self, Color}};

fn group(name: &str) -> usize {
    match name {
        "ls"|"info"|"inspect"|"project"|"workspace"|"run"|"exec" => 0,
        "env"|"inventory"|"toolchain"|"catalog"|"vault" => 1,
        "storage"|"cache" => 2,
        "status"|"doctor"|"logs"|"gpu" => 3,
        _ => 4,
    }
}
pub fn command() -> Command {
    let mut cmd=Cli::command().color(clap::ColorChoice::Never);
    cmd.build();
    let mut groups: [Vec<String>;5]=Default::default();
    for sub in cmd.get_subcommands().filter(|s|!s.is_hide_set()) {
        let aliases=sub.get_visible_aliases().collect::<Vec<_>>();
        let alias=if aliases.is_empty() { String::new() } else { format!(" [aliases: {}]",aliases.join(", ")) };
        groups[group(sub.get_name())].push(format!("  {}{}\n      {}\n",sub.get_name(),alias,sub.get_about().map(|s|s.to_string()).unwrap_or_default()));
    }
    let names=["Projects and execution","Environments and runtimes","Storage and caches","Diagnostics","Agent and advanced management"];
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
        for heading in ["Projects and execution:","Environments and runtimes:","Storage and caches:","Diagnostics:","Agent and advanced management:"] { assert!(text.contains(heading)); }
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
