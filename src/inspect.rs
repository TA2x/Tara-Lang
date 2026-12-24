//! Static inventory of a verified module. No process input, package
//! manifests or host libraries are consulted when scanning bytecode.
use crate::{
    format::{self, Code},
    native,
    standard::Service,
    Verified,
};
use serde::Serialize;
use std::{collections::BTreeSet, io::Write};

pub fn version(tool: &str) -> String {
    format!(
        "{tool} {} (TBC {}.0 through {}.{})",
        env!("CARGO_PKG_VERSION"),
        format::VERSION,
        format::VERSION,
        format::MAX_MINOR
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Permission {
    Stdin,
    Read,
    Write,
    Network,
    SQLite,
    Timer,
    Native,
}

impl Permission {
    pub fn name(self) -> &'static str {
        match self {
            Self::Stdin => "stdin",
            Self::Read => "read",
            Self::Write => "write",
            Self::Network => "network",
            Self::SQLite => "sqlite",
            Self::Timer => "timer",
            Self::Native => "native",
        }
    }
}

// Intentionally exhaustive. Adding a standard operation requires deciding
// whether it can access the host, independently of its wire ID.
fn permission(service: Service) -> Option<Permission> {
    use Service::*;
    Some(match service {
        ReadLine => Permission::Stdin,
        Read | Exists => Permission::Read,
        WriteFile | Append => Permission::Write,
        TcpListen | TcpConnect | TcpAccept | TcpAddress | TcpRead | TcpWrite | TcpClose
        | UdpBind | UdpAddress | UdpSend | UdpReceive | UdpClose | UdpFrom | HttpGet | HttpPost
        | HttpListen | HttpAddress | HttpAccept | HttpRespond | HttpClose => Permission::Network,
        DbOpen | DbClose | DbExecute | DbQuery => Permission::SQLite,
        Sqrt | Pow | Floor | Ceil | Round | Abs | Trim | Upper | Lower | ByteCount | Length
        | Contains | StartsWith | EndsWith | ParseInt | FromInt | Write | Expect | Parse
        | Stringify | AsString | AsInt | AsFloat | AsBool | IsNull | At | Count | FromString
        | JsonInt | JsonFloat | JsonBool | NewArray | Add | New | Get | Set | Has | Remove
        | Keys | Null => return None,
    })
}

#[derive(Serialize)]
pub struct Inspection<'a> {
    pub schema: u8,
    pub tbc: String,
    pub minimum_tbc: String,
    pub functions: usize,
    pub blocks: usize,
    pub instructions: usize,
    pub permissions: BTreeSet<Permission>,
    pub services: BTreeSet<String>,
    pub native_packages: BTreeSet<&'a str>,
}

impl<'a> Inspection<'a> {
    pub fn new(program: &'a Verified, declared: Option<u16>) -> Self {
        let m = program.module();
        let minimum = m.minor();
        let mut info = Self {
            schema: 1,
            tbc: format!("{}.{}", format::VERSION, declared.unwrap_or(minimum)),
            minimum_tbc: format!("{}.{minimum}", format::VERSION),
            functions: m.functions.len(),
            blocks: 0,
            instructions: 0,
            permissions: BTreeSet::new(),
            services: BTreeSet::new(),
            native_packages: BTreeSet::new(),
        };
        for block in m.functions.iter().flat_map(|f| &f.blocks) {
            info.blocks += 1;
            info.instructions += block.ops.len() + 1;
            for op in &block.ops {
                match op.code {
                    Code::Service => {
                        let service = Service::decode(op.b).expect("verified service");
                        let spec = service.signature();
                        info.services
                            .insert(format!("{}.{}", spec.module, spec.name));
                        if let Some(access) = permission(service) {
                            info.permissions.insert(access);
                        }
                    }
                    Code::Native => {
                        info.permissions.insert(Permission::Native);
                        info.native_packages
                            .insert(native::name(m, op.b).expect("verified native identifier"));
                    }
                    Code::Sleep => {
                        info.permissions.insert(Permission::Timer);
                    }
                    _ => {}
                }
            }
        }
        info
    }

    pub fn report(&self, mut out: impl Write, json: bool) -> std::io::Result<()> {
        if json {
            serde_json::to_writer(&mut out, self)?;
            return writeln!(out);
        }
        writeln!(
            out,
            "TBC {}  minimum {}  verified",
            self.tbc, self.minimum_tbc
        )?;
        writeln!(
            out,
            "{} functions  {} blocks  {} instructions",
            self.functions, self.blocks, self.instructions
        )?;
        let names = self
            .permissions
            .iter()
            .map(|p| p.name())
            .collect::<Vec<_>>()
            .join(",");
        writeln!(
            out,
            "Host access  {}",
            if names.is_empty() { "none" } else { &names }
        )?;
        if !self.services.is_empty() {
            writeln!(
                out,
                "Services  {}",
                self.services
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            )?;
        }
        if !self.native_packages.is_empty() {
            writeln!(
                out,
                "Native packages  {}",
                self.native_packages
                    .iter()
                    .copied()
                    .collect::<Vec<_>>()
                    .join(", ")
            )?;
        }
        Ok(())
    }
}
