use std::sync::Arc;

use suite_library::dto::UploadMeta;
use suite_library::server::LibraryService;

use super::*;

struct Setup {
    dir: tempfile::TempDir,
    config: Config,
}

/// The record of a file as it was before the store.
#[derive(minicbor::Encode)]
struct OldBlob {
    #[n(0)]
    sha256: String,
    #[n(1)]
    media: String,
    #[n(2)]
    bytes: Vec<u8>,
}

struct Open {
    graph: Arc<GraphDb>,
    store: Arc<LocalBlobs>,
    library: LibraryService,
    who: ses_ports::Principal,
}

impl Setup {
    fn new(encrypted: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name).to_str().unwrap().to_string();
        let (data, key) = (at("data"), at("key"));
        let mut config = Config::from_lookup(|name| match name {
            "SES_DATA_DIR" => Some(data.clone()),
            "SES_KEY_FILE" => Some(key.clone()),
            "SES_ADDR" => Some("127.0.0.1:0".into()),
            _ => None,
        })
        .unwrap();
        ses_graph::keys::LedgerKey::create(config.key_file.as_ref().unwrap()).unwrap();
        if !encrypted {
            config.key_file = None;
        }
        std::fs::create_dir_all(&config.data_dir).unwrap();
        Self { dir, config }
    }

    fn run(&self, args: &[&str]) -> Result<String, String> {
        run(&self.config, &args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>())
    }

    fn keys(&self, command: &str) -> String {
        crate::keys::run(&self.config, &[command.to_string()], &mut "".as_bytes()).unwrap()
    }

    fn open(&self) -> Open {
        let (key, _) = crate::keys::for_start(&self.config).unwrap();
        let graph = Arc::new(GraphDb::open_with(&self.config.data_dir, key.as_ref()).unwrap());
        let store = Arc::new(for_start(&graph, &self.config).unwrap());
        let work = Arc::new(suite_project::server::ProjectService::new(graph.clone()));
        Open {
            library: LibraryService::new(graph.clone(), work, store.clone()),
            graph,
            store,
            who: ses_ports::Principal {
                person: NodeRef::new(spaces::PERSON.id, 5),
                name: "Ada".into(),
                email: "ada@example.com".into(),
                roles: vec![ses_ports::Role::Admin],
            },
        }
    }

    fn backups(&self) -> String {
        self.dir.path().join("backups").to_str().unwrap().to_string()
    }
}

impl Open {
    fn add(&self, name: &str, bytes: &[u8]) -> NodeRef {
        let meta = UploadMeta { filename: name.into(), ..Default::default() };
        self.library.upload_shared(&self.who, &meta, bytes.to_vec()).unwrap().id
    }

    fn read(&self, doc: NodeRef) -> Vec<u8> {
        let file = self.library.open(&self.who, doc).unwrap();
        self.library.read_part(&file, 0, file.size).unwrap()
    }

    /// Store `bytes` as a server from before the file store did.
    fn add_old(&self, name: &str, bytes: &[u8]) -> NodeRef {
        let doc = self.add(name, bytes);
        let blob = self.graph.follow(&self.library.doc(&self.who, doc).unwrap().edition.id, "edition.stores", "blob").unwrap().unwrap();
        let old = OldBlob {
            sha256: ses_blobs::hash_bytes(bytes).to_string(),
            media: "application/pdf".into(),
            bytes: bytes.to_vec(),
        };
        self.graph.apply(vec![Op::put_cbor(blob, &old).unwrap()]).unwrap();
        for found in self.store.found().unwrap() {
            self.store.delete(&found).unwrap();
        }
        doc
    }

    fn saves(&self, doc: NodeRef) -> Vec<(u32, u128)> {
        let claims = self.graph.history_claims(&doc).unwrap();
        claims.iter().map(|claim| (claim.session, claim.revision.into())).collect()
    }
}

fn big(seed: u8) -> Vec<u8> {
    (0..700_000u32).map(|i| (i / 3) as u8 ^ seed).collect()
}

fn size_on_disk(dir: &Path) -> u64 {
    let entries = std::fs::read_dir(dir).unwrap().map(|entry| entry.unwrap().path());
    entries.map(|path| if path.is_dir() { size_on_disk(&path) } else { path.metadata().unwrap().len() }).sum()
}

#[test]
fn files_move_out_of_the_ledger_and_open_as_before() {
    for encrypted in [false, true] {
        let ses = Setup::new(encrypted);
        let (a, b, saves) = {
            let server = ses.open();
            let a = server.add_old("hanger.pdf", &big(1));
            (a, server.add("new.dwg", &big(2)), server.saves(a))
        };
        // `add` came after `add_old` cleared the store, so `b` is in it.
        let ledger = ses.config.data_dir.join(LEDGER_DIR);
        let files = ses.config.data_dir.join("files");
        let before = size_on_disk(&files);
        let said = ses.run(&["files", "move", "--dry-run"]).unwrap();
        assert!(said.contains("1 files") && said.contains("Nothing changed"), "{said}");
        assert_eq!(size_on_disk(&files), before);

        let said = ses.run(&["files", "move"]).unwrap();
        assert!(said.contains("1 files, 683 KB") || said.contains("1 files, 684 KB"), "{said}");
        assert_eq!(said.contains("Recovery code"), encrypted, "{said}");
        assert!(size_on_disk(&ledger) < 200_000, "{}", size_on_disk(&ledger));
        let server = ses.open();
        assert_eq!(server.read(a), big(1));
        assert_eq!(server.read(b), big(2));
        assert_eq!(server.saves(a), saves, "the record keeps the time it was saved");
        drop(server);
        assert!(ses.run(&["files", "check"]).unwrap().contains("All 2 files are whole"));
        assert!(ses.run(&["files", "move"]).unwrap().contains("Nothing to move"));
    }
}

#[test]
fn files_are_encrypted_with_the_ledger_and_turned_back_with_it() {
    let mut ses = Setup::new(true);
    let key = ses.config.key_file.take();
    let doc = ses.open().add("fees.txt", b"Fee: 12,500");
    ses.config.key_file = key;
    let shown = |dir: &Path| {
        LocalBlobs::open(dir, None).unwrap().found().unwrap().iter().any(|f| std::fs::read(&f.path).unwrap() == b"Fee: 12,500")
    };
    assert!(shown(&ses.config.data_dir));
    let said = ses.keys("encrypt");
    assert!(said.contains("1 files are encrypted") && said.contains("Recovery code"), "{said}");
    assert!(!shown(&ses.config.data_dir));
    assert!(ses.keys("encrypt").contains("encrypted already"));
    assert_eq!(ses.open().read(doc), b"Fee: 12,500");
    let second = ses.open().add("more.txt", b"More");

    let said = ses.keys("decrypt");
    assert!(said.contains("2 files are plain again"), "{said}");
    ses.config.key_file = None;
    let server = ses.open();
    assert!(!server.store.seals());
    assert_eq!((server.read(doc), server.read(second)), (b"Fee: 12,500".to_vec(), b"More".to_vec()));
}

#[test]
fn a_backup_puts_back_a_lost_data_folder() {
    for encrypted in [false, true] {
        let ses = Setup::new(encrypted);
        let to = ses.backups();
        let a = ses.open().add("a.pdf", &big(1));
        assert!(ses.run(&["backup", &to]).unwrap().contains("1 new files of 1"));
        // Names go by the second.
        std::thread::sleep(Duration::from_millis(1100));
        let b = ses.open().add("b.pdf", &big(2));
        assert!(ses.run(&["backup", &to]).unwrap().contains("1 new files of 2"));
        let said = ses.run(&["restore", &to, "--check"]).unwrap();
        assert!(said.contains("all 2 files") && said.contains("Nothing changed"), "{said}");

        std::fs::remove_dir_all(&ses.config.data_dir).unwrap();
        assert!(ses.run(&["files", "check"]).is_err());
        ses.run(&["restore", &to]).unwrap();
        let server = ses.open();
        assert_eq!((server.read(a), server.read(b)), (big(1), big(2)));
        drop(server);

        // One file goes bad: found, kept out of the backup, mended from it.
        let found = ses.open().store.found().unwrap();
        let mut bytes = std::fs::read(&found[0].path).unwrap();
        bytes[300_000] ^= 1;
        std::fs::write(&found[0].path, bytes).unwrap();
        let said = ses.run(&["files", "check"]).unwrap_err();
        assert!(said.contains("1 of 2 files are missing or damaged"), "{said}");
        let said = ses.run(&["restore", &to]).unwrap();
        assert!(said.contains("1 files into") && said.contains("before-restore"), "{said}");
        ses.run(&["files", "check"]).unwrap();
        assert!(ses.run(&["backup", ses.config.data_dir.join("b").to_str().unwrap()]).unwrap_err().contains("another disk"));
    }
}

#[test]
fn a_backup_with_a_bad_file_restores_nothing() {
    let ses = Setup::new(false);
    let to = ses.backups();
    let doc = ses.open().add("a.pdf", &big(1));
    ses.run(&["backup", &to]).unwrap();
    let held = LocalBlobs::open(Path::new(&to), None).unwrap().found().unwrap();
    std::fs::remove_file(&held[0].path).unwrap();
    assert!(ses.run(&["restore", &to]).unwrap_err().contains("Nothing was restored"));
    assert_eq!(ses.open().read(doc), big(1));
    assert!(ses.run(&["restore", ses.dir.path().to_str().unwrap()]).unwrap_err().contains("no backup"));
}

#[test]
fn only_old_files_that_nothing_names_are_cleaned() {
    let ses = Setup::new(false);
    let server = ses.open();
    let doc = server.add("a.pdf", b"kept");
    for bytes in [&b"left behind"[..], b"just now"] {
        server.store.put("nobody", bytes).unwrap();
    }
    let old = SystemTime::now() - UNUSED_KEPT * 2;
    for found in server.store.found().unwrap() {
        if std::fs::read(&found.path).unwrap() != b"just now" {
            std::fs::File::options().write(true).open(&found.path).unwrap().set_modified(old).unwrap();
        }
    }
    drop(server);
    assert!(ses.run(&["files", "clean", "--dry-run"]).unwrap().contains("1 files that no record names would be"));
    assert!(ses.run(&["files", "clean"]).unwrap().contains("1 are newer"));
    let server = ses.open();
    assert_eq!(server.store.found().unwrap().len(), 2);
    assert_eq!(server.read(doc), b"kept");
}

#[test]
fn nothing_runs_while_a_server_has_the_files_open() {
    let ses = Setup::new(false);
    let _server = ses.open();
    for args in [&["files", "check"][..], &["files", "clean"], &["backup", "/nowhere"]] {
        assert!(ses.run(args).is_err(), "{args:?}");
    }
    assert!(ses.run(&["files"]).unwrap_err().contains("unknown command"));
    assert!(ses.run(&["restore", "--check"]).unwrap_err().contains("unknown command"));
}
