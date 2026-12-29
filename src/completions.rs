//! `censoria completions`: shell completion scripts.
//!
//! Flag names are read from `censoria <command> -h` while the user types, so the scripts
//! always match the installed version.

use crate::errors::{Error, Result, ERR_INVALID_REQUEST};
use crate::COMMANDS;

const BASH: &str = r#"# bash completion for censoria: source <(censoria completions bash)
_censoria() {
    local cur=${COMP_WORDS[COMP_CWORD]}
    if [[ $COMP_CWORD -eq 1 ]]; then
        COMPREPLY=($(compgen -W "@COMMANDS@" -- "$cur"))
    elif [[ ${COMP_WORDS[1]} == completions ]]; then
        COMPREPLY=($(compgen -W "bash zsh fish" -- "$cur"))
    elif [[ ${COMP_WORDS[1]} == models && $COMP_CWORD -eq 2 && $cur != -* ]]; then
        COMPREPLY=($(compgen -W "available install update" -- "$cur"))
    elif [[ $cur == -* ]]; then
        COMPREPLY=($(compgen -W "$(censoria "${COMP_WORDS[1]}" -h 2>/dev/null | sed -n 's/^    \(--[^ ]*\).*/\1/p')" -- "$cur"))
    else
        COMPREPLY=($(compgen -f -- "$cur"))
    fi
}
complete -o filenames -o bashdefault -F _censoria censoria
"#;

const ZSH: &str = r#"#compdef censoria
# zsh completion for censoria: source <(censoria completions zsh), or save as _censoria in $fpath
_censoria() {
    if (( CURRENT == 2 )); then
        compadd -- @COMMANDS@
    elif [[ $words[2] == completions ]]; then
        compadd -- bash zsh fish
    elif [[ $words[2] == models && $PREFIX != -* ]] && (( CURRENT == 3 )); then
        compadd -- available install update
    elif [[ $PREFIX == -* ]]; then
        local -a flags
        flags=(${(f)"$(censoria $words[2] -h 2>/dev/null | sed -n 's/^    \(--[^ ]*\).*/\1/p')"})
        compadd -- $flags
    else
        _files
    fi
}
if [[ $funcstack[1] == _censoria ]]; then
    _censoria "$@"
else
    compdef _censoria censoria
fi
"#;

const FISH: &str = r#"# fish completion for censoria: censoria completions fish | source
function __censoria_flags
    set -l cmd (commandline -opc)[2]
    censoria $cmd -h 2>/dev/null | string replace -rf -- '^    (--\S+).*' '$1'
end
complete -c censoria -n __fish_use_subcommand -f -a "@COMMANDS@"
complete -c censoria -n '__fish_seen_subcommand_from completions' -f -a "bash zsh fish"
complete -c censoria -n '__fish_seen_subcommand_from models; and not __fish_seen_subcommand_from available install update' -f -a "available install update"
complete -c censoria -n 'not __fish_use_subcommand; and string match -q -- "-*" (commandline -ct)' -f -a '(__censoria_flags)'
"#;

pub fn script(args: &[String]) -> Result<String> {
    let script = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["bash"] => BASH,
        ["zsh"] => ZSH,
        ["fish"] => FISH,
        _ => {
            return Err(Error::new(
                ERR_INVALID_REQUEST,
                "usage: censoria completions bash|zsh|fish",
            ))
        }
    };
    let names: Vec<&str> = COMMANDS
        .iter()
        .map(|c| c.0)
        .filter(|c| !c.contains(' '))
        .collect();
    Ok(script.replace("@COMMANDS@", &names.join(" ")))
}
