use super::*;

fn key() -> Option<FilesKey> {
    Some(FilesKey::from_bytes([7; 32]))
}

/// Bytes that differ from place to place.
fn bytes(len: usize) -> Vec<u8> {
    (0..len as u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect()
}

fn both(test: impl Fn(&Path, Option<FilesKey>)) {
    for key in [None, key()] {
        test(tempfile::tempdir().unwrap().path(), key);
    }
}

const U: usize = UNIT as usize;

#[test]
fn a_file_reads_back_whole_and_in_parts() {
    both(|dir, key| {
        let store = LocalBlobs::open(dir, key).unwrap();
        for len in [1, U - 1, U, U + 1, 3 * U + 5] {
            let data = bytes(len);
            let stored = store.put("aj", &data).unwrap();
            assert_eq!(stored, StoredBlob { hash: hash_bytes(&data), size: len as u64 });
            assert_eq!(store.size(&stored.hash).unwrap(), Some(len as u64));
            assert_eq!(store.read_all(&stored.hash).unwrap(), data);
            assert_eq!(store.verify(&stored.hash).unwrap(), stored);
            for (from, part) in [(0, 1), (len / 2, U + 3), (len - 1, 9), (len, 4), (len + 9, 4)] {
                let want = &data[from.min(len)..(from + part).min(len)];
                assert_eq!(store.read(&stored.hash, from as u64, part as u64).unwrap(), want);
            }
        }
        assert!(matches!(store.put("aj", b""), Err(SesError::Invalid(_))));
        let none = hash_bytes(b"never stored");
        assert_eq!(store.size(&none).unwrap(), None);
        assert!(matches!(store.read(&none, 0, 1), Err(SesError::NotFound(_))));
    });
}

#[test]
fn the_same_bytes_are_one_file_and_leave_nothing_behind() {
    both(|dir, key| {
        let store = LocalBlobs::open(dir, key).unwrap();
        store.put("aj", &bytes(U + 9)).unwrap();
        store.put("sam", &bytes(U + 9)).unwrap();
        assert_eq!(store.found().unwrap().len(), 1);
        assert_eq!(std::fs::read_dir(dir.join("files/incoming")).unwrap().count(), 0);
    });
}

#[test]
fn an_upload_goes_on_after_the_server_stopped_in_the_middle_of_a_write() {
    both(|dir, key| {
        let data = bytes(5 * U + 77);
        let size = data.len() as u64;
        let id = {
            let store = LocalBlobs::open(dir, key.clone()).unwrap();
            let id = store.begin("aj", size).unwrap();
            store.append(id, 0, &data[..2 * U]).unwrap();
            id
        };
        // Half of the next unit reached the disk.
        let path = dir.join("files/incoming").join(id.to_string());
        OpenOptions::new().append(true).open(path).unwrap().write_all(&[9; 1000]).unwrap();

        let store = LocalBlobs::open(dir, key).unwrap();
        let state = store.upload(id).unwrap();
        assert_eq!(state, UploadState { owner: "aj".into(), size, held: 2 * UNIT });
        assert!(matches!(store.finish(id), Err(SesError::Conflict(_))));
        store.append(id, state.held, &data[2 * U..3 * U]).unwrap();
        store.append(id, 3 * UNIT, &data[3 * U..]).unwrap();
        let stored = store.finish(id).unwrap();
        assert_eq!(store.read_all(&stored.hash).unwrap(), data);
        assert!(matches!(store.upload(id), Err(SesError::NotFound(_))));
    });
}

#[test]
fn a_piece_out_of_place_is_refused_and_changes_nothing() {
    both(|dir, key| {
        let store = LocalBlobs::open(dir, key).unwrap();
        let data = bytes(2 * U + 1);
        let id = store.begin("aj", data.len() as u64).unwrap();
        store.append(id, 0, &data[..U]).unwrap();
        assert!(matches!(store.append(id, 0, &data[..U]), Err(SesError::Conflict(_))));
        assert!(matches!(store.append(id, UNIT, &data[U..U + 5]), Err(SesError::Invalid(_))));
        assert!(matches!(store.append(id, UNIT, &bytes(U + 2)), Err(SesError::Invalid(_))));
        assert_eq!(store.upload(id).unwrap().held, UNIT);
        store.append(id, UNIT, &data[U..]).unwrap();
        assert_eq!(store.finish(id).unwrap().hash, hash_bytes(&data));
        let id = store.begin("aj", 10).unwrap();
        store.cancel(id).unwrap();
        store.cancel(id).unwrap();
        assert!(store.upload(id).is_err());
    });
}

fn flip(path: &Path, at: usize) {
    let mut on_disk = std::fs::read(path).unwrap();
    on_disk[at] ^= 1;
    std::fs::write(path, on_disk).unwrap();
}

#[test]
fn damage_is_found_and_storing_the_file_again_mends_it() {
    both(|dir, key| {
        let store = LocalBlobs::open(dir, key).unwrap();
        let data = bytes(2 * U);
        let hash = store.put("aj", &data).unwrap().hash;
        let path = store.found().unwrap()[0].path.clone();
        for broken in [true, false] {
            if broken {
                flip(&path, U + 100);
            } else {
                let file = OpenOptions::new().write(true).open(&path).unwrap();
                file.set_len(U as u64 + 3).unwrap();
            }
            assert!(store.verify(&hash).is_err());
            store.put("aj", &data).unwrap();
            assert_eq!(store.read_all(&hash).unwrap(), data);
        }
    });
}

#[test]
fn a_sealed_file_shows_neither_its_bytes_nor_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalBlobs::open(dir.path(), key()).unwrap();
    let data = b"Fee: 12,500. ".repeat(50_000);
    let hash = store.put("aj", &data).unwrap().hash;
    let found = store.found().unwrap().remove(0);
    assert!(found.sealed);
    assert!(!found.path.to_string_lossy().contains(&hash.to_string()[..16]));
    let on_disk = std::fs::read(&found.path).unwrap();
    assert!(!on_disk.windows(4).any(|w| w == b"Fee:"));

    // Two units of one file changed places: each is genuine, the order not.
    let unit = U + 28;
    let mut swapped = on_disk.clone();
    swapped[48..48 + unit].copy_from_slice(&on_disk[48 + unit..48 + 2 * unit]);
    swapped[48 + unit..48 + 2 * unit].copy_from_slice(&on_disk[48..48 + unit]);
    std::fs::write(&found.path, swapped).unwrap();
    assert!(store.read(&hash, 0, 5).is_err());
    std::fs::write(&found.path, &on_disk).unwrap();
    drop(store);

    let other = LocalBlobs::open(dir.path(), Some(FilesKey::from_bytes([8; 32]))).unwrap();
    assert!(other.verify(&hash).is_err());
}

#[test]
fn files_turn_sealed_and_back_and_read_all_the_while() {
    let dir = tempfile::tempdir().unwrap();
    let (keep, back) = (dir.path().join("plain"), dir.path().join("sealed"));
    let hashes: Vec<_> = {
        let plain = LocalBlobs::open(dir.path(), None).unwrap();
        [3, U, 2 * U + 1].map(|n| plain.put("aj", &bytes(n)).unwrap().hash).into()
    };
    let store = LocalBlobs::open(dir.path(), key()).unwrap();
    let all_read = |store: &LocalBlobs| hashes.iter().all(|hash| store.verify(hash).is_ok());
    assert!(all_read(&store));
    // One was turned before a run was cut short, its plain file still here.
    store.put("aj", &bytes(U)).unwrap();
    assert_eq!(store.change_form(&keep).unwrap(), 3);
    assert_eq!(store.change_form(&keep).unwrap(), 0);
    assert!(all_read(&store) && store.found().unwrap().iter().all(|f| f.sealed));
    drop(store);

    let store = LocalBlobs::open_to_unseal(dir.path(), key().unwrap()).unwrap();
    assert_eq!(store.change_form(&back).unwrap(), 3);
    drop(store);
    let store = LocalBlobs::open(dir.path(), None).unwrap();
    assert!(all_read(&store));

    flip(&store.found().unwrap()[0].path, 0);
    drop(store);
    let store = LocalBlobs::open(dir.path(), key()).unwrap();
    assert!(store.change_form(&keep).unwrap_err().to_string().contains("damaged"));
}

#[test]
fn a_backup_takes_new_files_only_and_mends_what_it_is_asked_to() {
    both(|dir, key| {
        let there = tempfile::tempdir().unwrap();
        let store = LocalBlobs::open(dir, key.clone()).unwrap();
        let backup = LocalBlobs::open(there.path(), key).unwrap();
        let hash = store.put("aj", &bytes(U + 1)).unwrap().hash;
        assert!(store.copy_into(&backup, &hash, false).unwrap());
        assert!(!store.copy_into(&backup, &hash, false).unwrap());
        backup.verify(&hash).unwrap();
        // Damage here is not carried into a backup, and is mended from one.
        flip(&store.found().unwrap()[0].path, 100);
        std::fs::remove_file(&backup.found().unwrap()[0].path).unwrap();
        assert!(store.copy_into(&backup, &hash, false).is_err());
        assert!(backup.found().unwrap().is_empty());
        backup.put("aj", &bytes(U + 1)).unwrap();
        assert!(backup.copy_into(&store, &hash, true).unwrap());
        store.verify(&hash).unwrap();
    });
}

#[test]
fn what_nothing_uses_is_told_apart() {
    both(|dir, key| {
        let store = LocalBlobs::open(dir, key).unwrap();
        let used = store.put("aj", b"used").unwrap().hash;
        store.put("aj", b"unused").unwrap();
        let unused = store.unused(&HashSet::from([used])).unwrap();
        assert_eq!(unused.len(), 1);
        store.delete(&unused[0]).unwrap();
        assert_eq!(store.found().unwrap().len(), 1);
        store.verify(&used).unwrap();
    });
}

#[test]
fn old_uploads_are_dropped_and_new_ones_stay() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalBlobs::open(dir.path(), None).unwrap();
    let id = store.begin("aj", 10).unwrap();
    assert_eq!(store.drop_old_uploads(UPLOAD_KEPT).unwrap(), 0);
    store.upload(id).unwrap();
    assert_eq!(store.drop_old_uploads(Duration::ZERO).unwrap(), 1);
    assert_eq!(std::fs::read_dir(dir.path().join("files/incoming")).unwrap().count(), 0);
}

#[test]
fn only_one_holds_the_store_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalBlobs::open(dir.path(), None).unwrap();
    let said = LocalBlobs::open(dir.path(), None).err().unwrap();
    assert!(said.to_string().contains("stop the server"), "{said}");
    drop(store);
    LocalBlobs::open(dir.path(), None).unwrap();
}

#[test]
fn a_file_larger_than_the_disk_is_refused_before_it_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    let store = LocalBlobs::open(dir.path(), None).unwrap();
    let said = store.begin("aj", u64::MAX / 2).unwrap_err();
    assert!(said.to_string().contains("no room"), "{said}");
}
