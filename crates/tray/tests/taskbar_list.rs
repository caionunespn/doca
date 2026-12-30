//! The buttons, badges and progress that programs give, with Windows' real ITaskbarList3, on a desktop nobody sees. The
//! test is the `progress` example, which `cargo test` also builds.
#[test]
fn what_programs_tell_the_taskbar_is_heard() {
    let me = std::env::current_exe().unwrap();
    let exe = me.ancestors().map(|p| p.join(r"examples\progress.exe")).find(|p| p.is_file()).expect("the example is not built: cargo test -p doca-tray");
    let out = std::process::Command::new(&exe).output().unwrap_or_else(|e| panic!("{}: {e}", exe.display()));
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && !said.contains("FAILED"), "{said}");
}
