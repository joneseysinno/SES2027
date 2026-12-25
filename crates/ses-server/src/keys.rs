//! `ses-server keys …`: encrypt the ledger and look after its key (ADR 0181).
//! All of it runs with the server stopped.

use std::io::BufRead;
use std::path::{Path, PathBuf};

use ses_graph::{GraphDb, LEDGER_DIR};
use ses_graph::keys::{self, LedgerKey, RecoveryCode, Replaced};

use crate::config::Config;
use crate::files;

const HELP: &str = "\
ses-server keys <command>, with the server stopped and SES_KEY_FILE set:
  new              write a new key to SES_KEY_FILE
  encrypt          encrypt the ledger and the files with it and print a recovery code
  decrypt          turn the ledger and the files back into plain ones
  change OLD_FILE  lock the ledger with SES_KEY_FILE in place of OLD_FILE
  recovery-code    make and print a new recovery code
  recover          the key file is lost: type the recovery code, and lock the
                   ledger with the new key in SES_KEY_FILE
";

/// Run `ses-server keys` with `args`. A recovery code is read from `input`.
pub fn run(config: &Config, args: &[String], input: &mut dyn BufRead) -> Result<String, String> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let data_dir = config.data_dir.as_path();
    if let ["new"] = args.as_slice() {
        let path = key_path(config)?;
        LedgerKey::create(path).map_err(text)?;
        return Ok(format!(
            "A new key is in {}.\n\
             Keep a copy away from this computer, and never with a backup of the data.\n",
            path.display()
        ));
    }
    if !matches!(
        args.as_slice(),
        ["encrypt" | "decrypt" | "recovery-code" | "recover"] | ["change", _]
    ) {
        return Err(format!("unknown command\n{HELP}"));
    }
    // The ledger has no lock of its own. A server on this address is most
    // likely the one that has it open.
    std::net::TcpListener::bind(config.addr)
        .map_err(|e| format!("stop the server first: {} is in use ({e})", config.addr))?;
    let key = LedgerKey::read(key_path(config)?).map_err(text)?;
    match args.as_slice() {
        // The ledger is done and the files perhaps not: a run was stopped, or
        // the ledger was encrypted before there was a file store.
        ["encrypt"] if data_dir.join(LEDGER_DIR).exists() && GraphDb::open_with(data_dir, Some(&key)).is_ok() => {
            Ok(match files::seal(data_dir, &key)? {
                none if none.is_empty() => "The ledger and its files are encrypted already.\n".into(),
                did => format!("The ledger was encrypted already.\n{did}"),
            })
        }
        ["encrypt"] => match keys::encrypt(data_dir, &key).map_err(text)? {
            // The code goes out even when the files fail: it is shown once.
            Replaced::Done { kept, code } => Ok(format!(
                "The ledger is encrypted, and every record matches the old one.\n{}\
                 The old ledger is still readable by anyone, at {}.\n\
                 Start the server, check your work, then delete that folder and old backups.\n",
                code.map(|code| keep(&code)).unwrap_or_default(),
                kept.display()
            ) + &sealed(data_dir, &key)),
            Replaced::Finished => Ok("Finished what an earlier run began: the new ledger is in \
                 place.\nIts recovery code was never shown. Make one with: \
                 ses-server keys recovery-code\n"
                .to_string()
                + &sealed(data_dir, &key)),
        },
        ["decrypt"] => {
            // The files first: their key is in the ledger.
            let files = if data_dir.join(LEDGER_DIR).exists() { files::unseal(data_dir, &key)? } else { String::new() };
            Ok(match keys::decrypt(data_dir, &key).map_err(text)? {
                Replaced::Done { kept, .. } => format!(
                    "{files}The ledger is plain again. Unset SES_KEY_FILE before you start the server.\n\
                     The encrypted one is kept at {}.\n",
                    kept.display()
                ),
                Replaced::Finished => "Finished what an earlier run began: the new ledger is in place.\n".into(),
            })
        }
        ["change", old] => {
            let old = LedgerKey::read(Path::new(old)).map_err(text)?;
            keys::change(data_dir, &old, &key).map_err(text)?;
            Ok("The ledger opens with the new key. Backups made before today still need the \
                old one.\n"
                .into())
        }
        ["recovery-code"] => {
            let code = keys::new_recovery_code(data_dir, &key).map_err(text)?;
            Ok(keep(&code))
        }
        ["recover"] => {
            eprintln!("Type the recovery code and press Enter:");
            let mut line = String::new();
            input.read_line(&mut line).map_err(|e| e.to_string())?;
            let code = RecoveryCode::parse(&line).map_err(text)?;
            keys::recover(data_dir, &code, &key).map_err(text)?;
            Ok("The ledger opens with the new key. The recovery code still works.\n".into())
        }
        _ => unreachable!("checked above"),
    }
}

/// What became of the files once the ledger is encrypted.
fn sealed(data_dir: &Path, key: &LedgerKey) -> String {
    files::seal(data_dir, key).unwrap_or_else(|e| {
        format!("The FILES are not all encrypted yet: {e}\nRun ses-server keys encrypt again to go on.\n")
    })
}

/// The code, and what it is for.
pub fn keep(code: &RecoveryCode) -> String {
    format!(
        "\n  Recovery code: {}\n\n\
         Write it down and lock it away. It is shown only once. It opens the ledger if the key \
         file is lost;\nwithout both, nobody can read the data again.\n",
        code.text()
    )
}

/// The key in `SES_KEY_FILE`, if that is set.
pub(crate) fn read(config: &Config) -> Result<Option<LedgerKey>, String> {
    if config.key_file.is_none() {
        return Ok(None);
    }
    LedgerKey::read(key_path(config)?).map(Some).map_err(text)
}

/// The key the server starts with. A ledger that does not exist yet gets a
/// recovery code, to be shown once it does.
pub fn for_start(config: &Config) -> Result<(Option<LedgerKey>, Option<RecoveryCode>), String> {
    let Some(key) = read(config)? else {
        return Ok((None, None));
    };
    if config.data_dir.join(LEDGER_DIR).exists() {
        return Ok((Some(key), None));
    }
    let (key, code) = key.with_recovery().map_err(text)?;
    Ok((Some(key), Some(code)))
}

fn key_path(config: &Config) -> Result<&Path, String> {
    let path = config.key_file.as_deref().ok_or("set SES_KEY_FILE to the path of the key file")?;
    // Whoever copies the data would copy the key with it.
    if absolute(path).starts_with(absolute(&config.data_dir)) {
        return Err(format!(
            "SES_KEY_FILE must be outside the data folder {}",
            config.data_dir.display()
        ));
    }
    Ok(path)
}

/// `path` without links, also when its last part does not exist yet.
pub(crate) fn absolute(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if let Ok(found) = path.canonicalize() {
        return found;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => absolute(parent).join(name),
        _ => path,
    }
}

fn text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ses_ports::{Graph as _, NodeRef, Op, SpaceDecl};

    struct Setup {
        dir: tempfile::TempDir,
        config: Config,
    }

    impl Setup {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let at = |name: &str| dir.path().join(name).to_str().unwrap().to_string();
            let (data, key) = (at("data"), at("key"));
            let config = Config::from_lookup(|name| match name {
                "SES_DATA_DIR" => Some(data.clone()),
                "SES_KEY_FILE" => Some(key.clone()),
                // Any free port.
                "SES_ADDR" => Some("127.0.0.1:0".into()),
                _ => None,
            });
            Self { config: config.unwrap(), dir }
        }

        fn run(&self, args: &[&str]) -> Result<String, String> {
            self.typed(args, "")
        }

        fn typed(&self, args: &[&str], input: &str) -> Result<String, String> {
            let args: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
            run(&self.config, &args, &mut input.as_bytes())
        }

        fn open(&self) -> Result<GraphDb, String> {
            let (key, _) = for_start(&self.config)?;
            GraphDb::open_with(&self.config.data_dir, key.as_ref()).map_err(text)
        }

        fn new_key_file(&mut self, name: &str) -> PathBuf {
            let old = self.config.key_file.replace(self.dir.path().join(name)).unwrap();
            self.run(&["new"]).unwrap();
            old
        }
    }

    const SPACE: SpaceDecl = SpaceDecl::new(900, "key-test");
    const NODE: NodeRef = NodeRef::new(900, 7);

    fn write(graph: &GraphDb, text: &str) {
        graph.declare(&[SPACE]).unwrap();
        let put = Op::Put { node: NODE, payload: text.as_bytes().to_vec(), tags: Vec::new() };
        graph.apply(vec![put]).unwrap();
    }

    fn history(graph: &GraphDb) -> Vec<Vec<u8>> {
        graph.declare(&[SPACE]).unwrap();
        graph.history(&NODE).unwrap()
    }

    fn code_in(out: &str) -> String {
        let line = out.lines().find(|line| line.contains("Recovery code: ")).unwrap();
        line.split(": ").nth(1).unwrap().to_string()
    }

    /// Whether any file under `dir` holds `text`.
    fn shows(dir: &Path, text: &str) -> bool {
        std::fs::read_dir(dir).unwrap().any(|entry| {
            let path = entry.unwrap().path();
            if path.is_dir() {
                return shows(&path, text);
            }
            let bytes = std::fs::read(path).unwrap();
            bytes.windows(text.len()).any(|part| part == text.as_bytes())
        })
    }

    #[test]
    fn a_ledger_is_encrypted_changed_recovered_and_turned_back() {
        let mut ses = Setup::new();
        let ledger = ses.config.data_dir.join(LEDGER_DIR);
        {
            let graph = GraphDb::open(&ses.config.data_dir).unwrap();
            write(&graph, "pay rate 41");
            write(&graph, "pay rate 42");
        }
        assert!(shows(&ledger, "pay rate"));
        ses.run(&["new"]).unwrap();
        let said = ses.open().err().unwrap();
        assert!(said.contains("keys encrypt"), "{said}");

        let said = ses.run(&["encrypt"]).unwrap();
        assert!(!shows(&ledger, "pay rate"));
        let expect = [b"pay rate 41".to_vec(), b"pay rate 42".to_vec()];
        let mut found = history(&ses.open().unwrap());
        found.sort();
        assert_eq!(found, expect);
        let said_plain = GraphDb::open(&ses.config.data_dir).err().unwrap().to_string();
        assert!(said_plain.contains("SES_KEY_FILE"), "{said_plain}");

        // A key changed on purpose.
        let old = ses.new_key_file("second");
        ses.open().err().unwrap();
        ses.run(&["change", old.to_str().unwrap()]).unwrap();
        ses.open().unwrap();

        // A key file lost, twice: with the first code, then with a new one.
        ses.new_key_file("third");
        let said_wrong = ses.open().err().unwrap();
        assert!(said_wrong.contains("keys recover"), "{said_wrong}");
        let code = code_in(&said);
        ses.typed(&["recover"], &format!("{}\n", code.to_uppercase())).unwrap();
        let next = code_in(&ses.run(&["recovery-code"]).unwrap());
        ses.new_key_file("fourth");
        let refused = ses.typed(&["recover"], &code).unwrap_err();
        assert!(refused.contains("recovery code"), "{refused}");
        ses.typed(&["recover"], &next).unwrap();
        assert_eq!(history(&ses.open().unwrap()).len(), 2);

        ses.run(&["decrypt"]).unwrap();
        ses.config.key_file = None;
        assert_eq!(history(&ses.open().unwrap()).len(), 2);
    }

    #[test]
    fn a_new_ledger_with_a_key_is_encrypted_and_has_a_code() {
        let mut ses = Setup::new();
        ses.run(&["new"]).unwrap();
        let (key, code) = for_start(&ses.config).unwrap();
        write(&GraphDb::open_with(&ses.config.data_dir, key.as_ref()).unwrap(), "pay rate 41");
        assert!(!shows(&ses.config.data_dir, "pay rate"));
        assert!(for_start(&ses.config).unwrap().1.is_none(), "only once");
        ses.new_key_file("other");
        ses.typed(&["recover"], &code.unwrap().text()).unwrap();
        assert_eq!(history(&ses.open().unwrap()).len(), 1);
    }

    #[test]
    fn a_swap_that_was_cut_short_is_finished_and_not_started_afresh() {
        let ses = Setup::new();
        write(&GraphDb::open(&ses.config.data_dir).unwrap(), "pay rate 41");
        ses.run(&["new"]).unwrap();
        ses.run(&["encrypt"]).unwrap();
        let ledger = ses.config.data_dir.join(LEDGER_DIR);
        std::fs::rename(&ledger, ses.config.data_dir.join("ledger.copy")).unwrap();
        let said = ses.open().err().unwrap();
        assert!(said.contains("interrupted"), "{said}");
        assert!(!ledger.exists());
        let said = ses.run(&["encrypt"]).unwrap();
        assert!(said.contains("recovery-code"), "{said}");
        assert_eq!(history(&ses.open().unwrap()).len(), 1);
    }

    #[test]
    fn a_key_file_is_never_written_over_or_kept_with_the_data() {
        let mut ses = Setup::new();
        ses.run(&["new"]).unwrap();
        let path = ses.config.key_file.clone().unwrap();
        let before = std::fs::read(&path).unwrap();
        ses.run(&["new"]).unwrap_err();
        assert_eq!(std::fs::read(&path).unwrap(), before);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        ses.config.key_file = Some(ses.config.data_dir.join("..").join("data").join("key"));
        let said = ses.run(&["new"]).unwrap_err();
        assert!(said.contains("outside"), "{said}");
        std::fs::write(&path, "not a key").unwrap();
        ses.config.key_file = Some(path);
        let said = ses.open().err().unwrap();
        assert!(said.contains("not an SES key file"), "{said}");
    }

    #[test]
    fn nothing_runs_while_a_server_listens() {
        let mut ses = Setup::new();
        ses.run(&["new"]).unwrap();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        ses.config.addr = server.local_addr().unwrap();
        let said = ses.run(&["encrypt"]).unwrap_err();
        assert!(said.contains("stop the server"), "{said}");
    }
}
