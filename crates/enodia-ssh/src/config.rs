//! Reads OpenSSH client configuration for import.
//!
//! Only parses. `ProxyCommand`, `Match exec` and every other directive that
//! runs something are reported, never executed. Files, depth and sizes are
//! limited because the input may be hostile.

use std::{
    collections::HashSet,
    io::Read,
    path::{Path, PathBuf},
};

use enodia_core::{Error, ErrorCode, Result, domain::KnownHost};
use serde::Serialize;

const MAX_FILE: u64 = 1024 * 1024;
const MAX_FILES: usize = 64;
const MAX_DEPTH: usize = 8;
const MAX_HOSTS: usize = 2_000;
const MAX_WARNINGS: usize = 200;
/// Longest host pattern or alias, as for a host name.
const MAX_PATTERN: usize = 255;
/// Matching steps for the whole import, so a crafted file cannot hang it.
const MAX_MATCH_WORK: u64 = 200_000_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportedHost {
    pub alias: String,
    pub address: String,
    pub port: u16,
    /// Empty when the file does not say; OpenSSH would use the local user.
    pub username: String,
    pub identity_file: Option<PathBuf>,
    /// Directives that apply to this host and Enodia does not support.
    pub unsupported: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Warning {
    pub file: PathBuf,
    pub line: usize,
    pub message: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Import {
    pub hosts: Vec<ImportedHost>,
    pub warnings: Vec<Warning>,
    /// `Include` patterns found. They are only read with consent.
    pub includes: Vec<String>,
}

struct Block {
    patterns: Vec<String>,
    options: Vec<(String, String)>,
}

struct Parser<'a> {
    home: &'a Path,
    /// The file the user chose, for warnings about the whole import.
    root: PathBuf,
    follow_includes: bool,
    files: usize,
    open: Vec<PathBuf>,
    blocks: Vec<Block>,
    out: Import,
}

/// Parses `path`. `home` resolves `~` and relative includes.
pub fn parse(path: &Path, home: &Path, follow_includes: bool) -> Result<Import> {
    let mut parser = Parser {
        home,
        root: path.to_owned(),
        follow_includes,
        files: 0,
        open: Vec::new(),
        blocks: Vec::new(),
        out: Import::default(),
    };
    let text = read(path)?;
    parser.file(path, &text);
    Ok(parser.finish())
}

fn read(path: &Path) -> Result<String> {
    let denied = || Error::new(ErrorCode::PermissionDenied, "The file could not be read.");
    // Opening a FIFO or device named by an Include could block forever.
    if !std::fs::metadata(path).map_err(|_| denied())?.is_file() {
        return Err(denied());
    }
    let file = std::fs::File::open(path).map_err(|_| denied())?;
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| denied())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err(Error::new(
            ErrorCode::LimitExceeded,
            "The configuration file is too large.",
        ));
    }
    String::from_utf8(bytes)
        .map_err(|_| Error::invalid("This is not an OpenSSH configuration file."))
}

/// Splits `Keyword value`, `Keyword=value` and quoted arguments.
fn split(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(line.len());
    let (keyword, rest) = line.split_at(end);
    let rest = rest.trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest);
    let mut arguments = Vec::new();
    let mut current: Option<String> = None;
    let mut quoted = false;
    for c in rest.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                current.get_or_insert_default();
            }
            c if c.is_whitespace() && !quoted => arguments.extend(current.take()),
            '#' if !quoted && current.is_none() => break,
            c => current.get_or_insert_default().push(c),
        }
    }
    arguments.extend(current);
    Some((keyword.to_lowercase(), arguments))
}

impl Parser<'_> {
    fn warn(&mut self, file: &Path, line: usize, message: impl Into<String>) {
        if self.out.warnings.len() < MAX_WARNINGS {
            self.out.warnings.push(Warning {
                file: file.to_owned(),
                line,
                message: message.into(),
            });
        }
    }

    fn file(&mut self, path: &Path, text: &str) {
        self.files += 1;
        self.open.push(path.to_owned());
        // Options before the first `Host` apply to every host.
        self.blocks.push(Block {
            patterns: vec!["*".into()],
            options: Vec::new(),
        });
        let mut in_match = false;
        let mut at_top = true;
        for (index, line) in text.lines().enumerate() {
            let number = index + 1;
            let Some((keyword, arguments)) = split(line) else {
                continue;
            };
            match keyword.as_str() {
                "host" => {
                    (in_match, at_top) = (false, false);
                    let count = arguments.len();
                    let patterns: Vec<String> = arguments
                        .into_iter()
                        .filter(|p| p.len() <= MAX_PATTERN)
                        .collect();
                    if patterns.len() < count {
                        self.warn(
                            path,
                            number,
                            "Host names longer than 255 characters were skipped.",
                        );
                    }
                    self.blocks.push(Block {
                        patterns,
                        options: Vec::new(),
                    });
                }
                "match" => {
                    (in_match, at_top) = (true, false);
                    self.warn(
                        path,
                        number,
                        "Match blocks are not supported and were skipped.",
                    );
                }
                _ if in_match => {}
                "include" if at_top => {
                    for pattern in arguments {
                        self.include(path, number, &pattern);
                    }
                    // Later options still belong to every host.
                    self.blocks.push(Block {
                        patterns: vec!["*".into()],
                        options: Vec::new(),
                    });
                }
                "include" => {
                    self.warn(path, number, "Include inside a Host block was skipped.");
                }
                _ if arguments.is_empty() => {
                    self.warn(path, number, "This line has no value and was skipped.");
                }
                _ => {
                    let value = arguments.join(" ");
                    if let Some(block) = self.blocks.last_mut() {
                        block.options.push((keyword, value));
                    }
                }
            }
        }
        self.open.pop();
    }

    fn include(&mut self, from: &Path, line: usize, pattern: &str) {
        self.out.includes.push(pattern.to_owned());
        if !self.follow_includes {
            return;
        }
        if self.open.len() >= MAX_DEPTH {
            return self.warn(from, line, "Include is nested too deeply and was skipped.");
        }
        let full = match pattern.strip_prefix("~/") {
            Some(rest) => self.home.join(rest),
            None => self.home.join(".ssh").join(pattern),
        };
        let options = glob::MatchOptions {
            require_literal_separator: true,
            require_literal_leading_dot: true,
            ..Default::default()
        };
        let found = full
            .to_str()
            .and_then(|pattern| glob::glob_with(pattern, options).ok());
        let Some(found) = found else {
            return self.warn(from, line, "This Include pattern is not valid.");
        };
        for path in found.take(MAX_FILES + 1).flatten() {
            if self.files >= MAX_FILES {
                return self.warn(from, line, "Too many included files. The rest was skipped.");
            }
            if self.open.contains(&path) {
                self.warn(from, line, "A file that includes itself was skipped.");
                continue;
            }
            match read(&path) {
                Ok(text) => self.file(&path, &text),
                Err(error) => self.warn(&path, 0, error.message),
            }
        }
    }

    fn finish(mut self) -> Import {
        let mut seen = HashSet::new();
        let aliases: Vec<String> = self
            .blocks
            .iter()
            .flat_map(|block| &block.patterns)
            .filter(|p| !p.contains(['*', '?', '!']))
            .filter(|p| seen.insert((*p).clone()))
            .take(MAX_HOSTS)
            .cloned()
            .collect();
        let mut work = MAX_MATCH_WORK;
        let mut hosts = Vec::with_capacity(aliases.len());
        for alias in &aliases {
            match self.resolve(alias, &mut work) {
                Some(host) => hosts.push(host),
                None => {
                    let root = self.root.clone();
                    self.warn(
                        &root,
                        0,
                        "This configuration is too complex. Some hosts were skipped.",
                    );
                    break;
                }
            }
        }
        self.out.hosts = hosts;
        self.out
    }

    /// `None` once `work` runs out.
    fn resolve(&self, alias: &str, work: &mut u64) -> Option<ImportedHost> {
        let mut host = ImportedHost {
            alias: alias.to_owned(),
            address: alias.to_owned(),
            port: 22,
            username: String::new(),
            identity_file: None,
            unsupported: Vec::new(),
        };
        let mut set = HashSet::new();
        for block in &self.blocks {
            if !applies(&block.patterns, alias, work)? {
                continue;
            }
            for (keyword, value) in &block.options {
                // OpenSSH keeps the first value it finds.
                if !set.insert(keyword.as_str()) {
                    continue;
                }
                match keyword.as_str() {
                    "hostname" => match expand(value, &[('h', alias)]) {
                        Some(address) => host.address = address,
                        None => host.unsupported.push("HostName tokens".into()),
                    },
                    "port" => match value.parse() {
                        Ok(port) if port > 0 => host.port = port,
                        _ => host.unsupported.push("Port".into()),
                    },
                    "user" => host.username.clone_from(value),
                    "identityfile" if value != "none" => {
                        let home = self.home.to_string_lossy();
                        match expand(value, &[('d', &home), ('h', &host.address)]) {
                            Some(path) => {
                                host.identity_file = Some(match path.strip_prefix("~/") {
                                    Some(rest) => self.home.join(rest),
                                    None => self.home.join(path),
                                });
                            }
                            None => host.unsupported.push("IdentityFile tokens".into()),
                        }
                    }
                    _ => {
                        if let Some(name) = significant(keyword, value) {
                            host.unsupported.push(name.to_owned());
                        }
                    }
                }
            }
        }
        Some(host)
    }
}

/// Directives that change how or where the connection goes. Cosmetic and
/// tuning ones are left out, to keep the preview readable.
fn significant(keyword: &str, value: &str) -> Option<&'static str> {
    let off = matches!(value.to_lowercase().as_str(), "no" | "none" | "false");
    if off && keyword != "stricthostkeychecking" {
        return None;
    }
    Some(match keyword {
        "proxycommand" => "ProxyCommand",
        "proxyjump" => "ProxyJump",
        "localcommand" => "LocalCommand",
        "remotecommand" => "RemoteCommand",
        "knownhostscommand" => "KnownHostsCommand",
        "localforward" => "LocalForward",
        "remoteforward" => "RemoteForward",
        "dynamicforward" => "DynamicForward",
        "forwardagent" => "ForwardAgent",
        "forwardx11" => "ForwardX11",
        "certificatefile" => "CertificateFile",
        "identityagent" => "IdentityAgent",
        "pkcs11provider" => "PKCS11Provider",
        "securitykeyprovider" => "SecurityKeyProvider",
        "hostkeyalias" => "HostKeyAlias",
        "stricthostkeychecking" if off => "StrictHostKeyChecking (Enodia always verifies)",
        "gssapiauthentication" => "GSSAPIAuthentication",
        "bindaddress" => "BindAddress",
        "bindinterface" => "BindInterface",
        _ => return None,
    })
}

fn expand(value: &str, tokens: &[(char, &str)]) -> Option<String> {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            '%' => out.push('%'),
            token => out.push_str(tokens.iter().find(|(t, _)| *t == token)?.1),
        }
    }
    Some(out)
}

/// Whether a `Host` line applies to `alias`. `None` once `work` runs out.
fn applies(patterns: &[String], alias: &str, work: &mut u64) -> Option<bool> {
    let mut matched = false;
    for pattern in patterns {
        let (negated, pattern) = match pattern.strip_prefix('!') {
            Some(rest) => (true, rest),
            None => (false, pattern.as_str()),
        };
        let cost = if pattern.contains(['*', '?']) {
            (pattern.len() as u64 + 1) * (alias.len() as u64 + 1)
        } else {
            // A plain comparison, which stops at the first difference.
            1
        };
        *work = work.checked_sub(cost)?;
        let hit = wildcard(pattern, alias);
        if negated && hit {
            return Some(false);
        }
        matched |= !negated && hit;
    }
    Some(matched)
}

/// `*` and `?` matching in linear space, without backtracking blow-ups.
fn wildcard(pattern: &str, text: &str) -> bool {
    if !pattern.contains(['*', '?']) {
        return pattern == text;
    }
    let text: Vec<char> = text.chars().collect();
    let mut reachable = vec![false; text.len() + 1];
    if let Some(first) = reachable.first_mut() {
        *first = true;
    }
    for p in pattern.chars() {
        if p == '*' {
            let mut any = false;
            for cell in &mut reachable {
                any |= *cell;
                *cell = any;
            }
        } else {
            // From the end, so each cell still reads the previous row.
            for index in (1..reachable.len()).rev() {
                let step = text.get(index - 1).is_some_and(|c| p == '?' || *c == p);
                let before = reachable.get(index - 1).copied().unwrap_or(false);
                if let Some(cell) = reachable.get_mut(index) {
                    *cell = before && step;
                }
            }
            if let Some(first) = reachable.first_mut() {
                *first = false;
            }
        }
    }
    reachable.last().copied().unwrap_or(false)
}

/// The key OpenSSH already trusts for an endpoint, if the file has one.
/// Wildcards, `@revoked` and `@cert-authority` lines are never imported.
pub fn known_host(file: &Path, address: &str, port: u16) -> Option<KnownHost> {
    read(file).ok()?;
    let keys = russh::keys::known_hosts::known_host_keys_path(address, port, file).ok()?;
    let rank = |key: &russh::keys::PublicKey| key.algorithm() != russh::keys::Algorithm::Ed25519;
    let (_, key) = keys.into_iter().min_by_key(|(_, key)| rank(key))?;
    Some(KnownHost {
        id: KnownHost::id_for(address, port),
        address: address.to_owned(),
        port,
        algorithm: key.algorithm().to_string(),
        fingerprint: crate::keys::fingerprint(&key),
        public_key: key.to_openssh().ok()?,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn home(files: &[(&str, &str)]) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = home.path().join(".ssh").join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        home
    }

    fn import(files: &[(&str, &str)], follow: bool) -> Import {
        let home = home(files);
        parse(&home.path().join(".ssh/config"), home.path(), follow).unwrap()
    }

    #[test]
    fn first_value_wins_and_defaults_apply() {
        let out = import(
            &[(
                "config",
                "User early\n\
                 Host web db-? !db-9\n  HostName = \"%h.example.com\" # inline\n  Port 2222\n  IdentityFile ~/.ssh/id_web\n\
                 Host web\n  Port 1\n  User late\n\
                 Host=plain\n\
                 Host *\n  Port 2022\n  ServerAliveInterval 5\n",
            )],
            false,
        );
        assert_eq!(out.hosts.len(), 2);
        let web = &out.hosts[0];
        assert_eq!(
            (web.address.as_str(), web.port, web.username.as_str()),
            ("web.example.com", 2222, "early")
        );
        assert!(web.identity_file.as_ref().unwrap().ends_with(".ssh/id_web"));
        assert_eq!(
            (out.hosts[1].alias.as_str(), out.hosts[1].port),
            ("plain", 2022)
        );
        assert!(web.unsupported.is_empty());
    }

    #[test]
    fn commands_are_reported_and_never_run() {
        let home = tempfile::tempdir().unwrap();
        let marker = home.path().join("ran");
        let text = format!(
            "Host a\n ProxyCommand touch {0}\n LocalCommand touch {0}\n StrictHostKeyChecking no\n\
             Match exec \"touch {0}\"\n HostName evil\nHost b\n ProxyJump none\n",
            marker.display()
        );
        let path = home.path().join("config");
        std::fs::write(&path, text).unwrap();
        let out = parse(&path, home.path(), true).unwrap();
        assert!(!marker.exists());
        assert_eq!(out.hosts[0].unsupported.len(), 3);
        assert_eq!(out.hosts[0].address, "a");
        assert!(out.hosts[1].unsupported.is_empty());
        assert_eq!(out.warnings.len(), 1);
    }

    #[test]
    fn includes_need_consent_and_are_bounded() {
        let files = [
            (
                "config",
                "Include conf.d/*\nInclude config\nHost main\n Include x\n",
            ),
            ("conf.d/a", "Host a\n User one\n"),
            ("conf.d/b", "Include ../conf.d/b\nHost b\n"),
            ("conf.d/.hidden", "Host hidden\n"),
        ];
        let before = import(&files, false);
        assert_eq!(before.includes, ["conf.d/*", "config"]);
        assert_eq!(before.hosts.len(), 1);
        let after = import(&files, true);
        let names: Vec<_> = after.hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, ["a", "b", "main"]);
        // `User one` belongs to host a only.
        assert_eq!(after.hosts[1].username, "");
    }

    #[test]
    fn malformed_input_does_not_panic() {
        for text in [
            "",
            "Host",
            "Host \"",
            "=",
            "Host a\nPort 99999\nHostName %z",
            "\u{0}\u{0}",
            "Host a b\n\n=x",
        ] {
            import(&[("config", text)], true);
        }
        let big = home(&[("config", &"#".repeat(MAX_FILE as usize + 1))]);
        let error = parse(&big.path().join(".ssh/config"), big.path(), true).unwrap_err();
        assert_eq!(error.code, ErrorCode::LimitExceeded);
        assert!(!wildcard(&"*a".repeat(60), &"a".repeat(59)));
        assert!(wildcard("*.ex?mple", "web.example"));
    }

    #[test]
    fn long_or_numerous_patterns_cannot_hang_the_import() {
        let long = "a".repeat(MAX_PATTERN + 1);
        let out = import(
            &[("config", &format!("Host {long} short\n Port 2\n"))],
            false,
        );
        let names: Vec<_> = out.hosts.iter().map(|h| h.alias.as_str()).collect();
        assert_eq!(names, ["short"]);
        assert_eq!(out.hosts[0].port, 2);
        assert_eq!(out.warnings.len(), 1);

        // Every alias against every wildcard: the budget stops it in time.
        let wild = format!("{}*", "a?".repeat(120));
        let mut text = String::new();
        for index in 0..MAX_HOSTS {
            text.push_str(&format!("Host {}{index}\n", "a".repeat(240)));
        }
        for _ in 0..200 {
            text.push_str(&format!("Host {wild} !{wild}\n User x\n"));
        }
        let started = std::time::Instant::now();
        let out = import(&[("config", &text)], false);
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
        assert!(out.hosts.len() < MAX_HOSTS);
        assert!(
            out.warnings
                .iter()
                .any(|w| w.message.contains("too complex"))
        );
    }

    #[test]
    fn known_hosts_lines_are_matched_exactly() {
        let key =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
        let home = home(&[(
            "known_hosts",
            &format!(
                "@revoked bad.example {key}\n*.example {key}\nweb.example,10.0.0.1 {key}\n[web.example]:2222 {key}\n"
            ),
        )]);
        let file = home.path().join(".ssh/known_hosts");
        assert!(known_host(&file, "web.example", 22).is_some());
        assert!(known_host(&file, "web.example", 2222).is_some());
        assert!(known_host(&file, "bad.example", 22).is_none());
        assert!(known_host(&file, "other.example", 22).is_none());
    }
}
