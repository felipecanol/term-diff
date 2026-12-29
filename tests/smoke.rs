mod common;
use common::TestRepo;

#[test]
fn temp_repo_helper_creates_commits() {
    let r = TestRepo::new();
    let a = r.commit("first", &[("a.txt", "one\n")]);
    let b = r.commit("second", &[("a.txt", "one\ntwo\n")]);
    assert_ne!(a, b);
    assert_eq!(r.git(&["log", "--format=%s"]), "second\nfirst");
}
