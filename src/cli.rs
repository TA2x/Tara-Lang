//! Execution options shared by the compiler and standalone TVM.
//! Only the operator's command line can set permissions and limits.
use crate::{
    inspect::{Inspection, Permission},
    native::project,
    Limits, Verified,
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

pub const FLAGS: &str = "--allow none|stdin,read,write,network,sqlite,timer,native  --fuel N  --frames N  --slots N  --buffer-bytes N  --string-bytes N  --output-bytes N";

#[derive(Default)]
pub struct RunOptions {
    allowed: Option<BTreeSet<Permission>>,
    profile: Option<bool>,
    grants: Vec<PathBuf>,
    limits: Limits,
}

fn parse_permissions(list: &str) -> Result<BTreeSet<Permission>, String> {
    let mut permissions = BTreeSet::new();
    if list == "none" {
        return Ok(permissions);
    }
    for name in list.split(',') {
        use Permission::*;
        let p = [Stdin, Read, Write, Network, SQLite, Timer, Native]
            .into_iter()
            .find(|p| p.name() == name)
            .ok_or_else(|| format!("unknown permission {name:?}. Use none or a comma-separated list of stdin, read, write, network, sqlite, timer, native"))?;
        if !permissions.insert(p) {
            return Err(format!("duplicate permission {name}"));
        }
    }
    Ok(permissions)
}

impl RunOptions {
    pub fn parse(command: &str, args: &[String]) -> Result<Self, String> {
        let mut options = Self {
            profile: (command == "profile").then_some(false),
            ..Self::default()
        };
        let mut seen = BTreeSet::new();
        let mut iter = args.iter();
        while let Some(flag) = iter.next() {
            if flag != "--trust" && !seen.insert(flag.as_str()) {
                return Err(format!("duplicate option {flag}"));
            }
            let mut value = || {
                iter.next()
                    .filter(|v| !v.starts_with("--"))
                    .ok_or_else(|| format!("{flag} needs a value"))
            };
            let number = || format!("{flag} needs a nonnegative whole number");
            let limits = &mut options.limits;
            match flag.as_str() {
                "--profile" | "--profile-json" if command == "tvm" && options.profile.is_none() => {
                    options.profile = Some(flag == "--profile-json")
                }
                "--json" if command == "profile" => options.profile = Some(true),
                "--allow" => options.allowed = Some(parse_permissions(value()?)?),
                "--trust" if command != "test" => options.grants.push(value()?.into()),
                "--fuel" => limits.fuel = value()?.parse().map_err(|_| number())?,
                "--slots" => limits.slots = value()?.parse().map_err(|_| number())?,
                "--frames" => limits.frames = value()?.parse().map_err(|_| number())?,
                "--output-bytes" => limits.output_bytes = value()?.parse().map_err(|_| number())?,
                "--string-bytes" => limits.string_bytes = value()?.parse().map_err(|_| number())?,
                "--buffer-bytes" => limits.buffer_bytes = value()?.parse().map_err(|_| number())?,
                _ => {
                    return Err(format!(
                        "invalid {command} option {flag:?}. Available controls: {FLAGS}"
                    ))
                }
            }
        }
        if !options.grants.is_empty()
            && options
                .allowed
                .as_ref()
                .is_some_and(|set| !set.contains(&Permission::Native))
        {
            return Err("--trust requires native in the explicit --allow list".into());
        }
        Ok(options)
    }

    /// Check the complete verified module before loading adapters, starting
    /// tasks or emitting output. Unrestricted runs avoid the extra scan.
    ///
    /// # Safety
    /// Only the operator may grant native trust. See [project::run].
    pub unsafe fn execute(&self, program: &Verified, entry: &Path) -> Result<(), String> {
        if let Some(allowed) = &self.allowed {
            let info = Inspection::new(program, None);
            let denied = info
                .permissions
                .difference(allowed)
                .map(|p| p.name())
                .collect::<Vec<_>>();
            if !denied.is_empty() {
                return Err(format!(
                    "host access denied before execution: {}. Review the program with Tara inspect",
                    denied.join(", ")
                ));
            }
        }
        match self.profile {
            Some(json) => project::profile(program, self.limits, entry, &self.grants, json),
            None => project::run(program, self.limits, entry, &self.grants),
        }
    }
}
