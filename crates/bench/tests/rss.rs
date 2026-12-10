//! The process's resident memory, read from `/proc` or `ps` with no unsafe code.

use fundamental_bench::Rss;
use fundamental_core::Error as _;

#[test]
fn the_resident_set_is_read_from_the_status_file_in_bytes() {
    let status = "Name:\tbench\nVmPeak:\t  9000 kB\nVmRSS:\t  2048 kB\nThreads:\t4\n";
    assert_eq!(
        Rss::from_status(status).expect("a size").bytes(),
        2048 * 1024
    );
}

#[test]
fn a_status_without_a_resident_set_is_refused() {
    let error = Rss::from_status("Name:\tbench\n").expect_err("no VmRSS");
    assert_eq!(error.error_code(), "BENCH_005");
}

#[test]
fn the_resident_set_ps_states_is_read_in_bytes() {
    assert_eq!(
        Rss::from_ps("  2048\n").expect("a size").bytes(),
        2048 * 1024
    );
    let error = Rss::from_ps("\n").expect_err("no number");
    assert_eq!(error.error_code(), "BENCH_005");
}

#[cfg(unix)]
#[test]
fn this_process_has_a_resident_set() {
    assert!(Rss::now().expect("read").bytes() > 0);
}
