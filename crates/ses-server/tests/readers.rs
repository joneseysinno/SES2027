//! A file's reader is a process of its own, and nothing it does reaches the
//! server (ADR 0223).

use std::time::{Duration, Instant};

use ses_file_read::{Apart, Limits};
use ses_ports::readings::{FileReader as _, Reading};
use ses_ports::{SesError, SesResult};

fn read(limits: Limits, media: &str, file: &[u8]) -> SesResult<(Reading, Vec<u8>)> {
    let reader = Apart { program: env!("CARGO_BIN_EXE_ses-server").into(), limits };
    reader.read(media, file.len() as u64, &mut |at, len| {
        let end = (at + len).min(file.len() as u64);
        Ok(file[at as usize..end as usize].to_vec())
    })
}

const PDF: &str = "application/pdf";

#[test]
fn a_file_is_read_in_another_process() {
    let pdf = ses_plan_read::sample::cad_plan_pdf();
    let (reading, picture) = read(Limits::default(), PDF, &pdf).unwrap();
    assert_eq!((reading.pages, reading.problem.as_str()), (1, ""));
    assert!(!reading.words[0].words.trim().is_empty());
    assert!(picture.starts_with(&[0x89, b'P', b'N', b'G']));
}

#[test]
fn a_reader_that_takes_too_long_is_stopped() {
    let began = Instant::now();
    let limits = Limits { time: Duration::ZERO, ..Limits::default() };
    let (reading, _) = read(limits, PDF, &ses_plan_read::sample::cad_plan_pdf()).unwrap();
    assert!(reading.problem.contains("too long"), "{}", reading.problem);
    assert!(began.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_reader_that_takes_too_much_memory_ends_alone() {
    let limits = Limits { memory: 20 << 20, ..Limits::default() };
    let (reading, _) = read(limits, "text/plain", &vec![b'a'; 30 << 20]).unwrap();
    assert!(reading.problem.contains("could not be read"), "{}", reading.problem);
}

#[test]
fn a_file_over_the_limit_is_not_sent() {
    let limits = Limits { size: 3, ..Limits::default() };
    let reader = Apart { program: "no such program".into(), limits };
    let (reading, _) = reader.read(PDF, 4, &mut |_, _| panic!("it was asked for")).unwrap();
    assert!(!reading.problem.is_empty());
}

#[test]
fn our_own_failures_are_errors_and_not_the_files_fault() {
    let reader = Apart { program: env!("CARGO_BIN_EXE_ses-server").into(), limits: Limits::default() };
    let lost = reader.read(PDF, 10, &mut |_, _| Err(SesError::Internal("the disk is gone".into())));
    assert!(lost.is_err_and(|e| e.message().contains("the disk is gone")));
    let none = Apart { program: "no such program".into(), limits: Limits::default() };
    assert!(none.read(PDF, 1, &mut |_, _| Ok(vec![0])).is_err());
}
