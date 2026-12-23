use std::{
    fs,
    process::Command,
    thread::sleep,
    time::{Duration, Instant},
};

#[test]
fn kill_leaves_no_fake() {
    let dir = tempfile::tempdir().unwrap();
    let (src, dst) = (dir.path().join("to.bin"), dir.path().join("dich"));
    let data: Vec<u8> = (0..512usize << 20).map(|i| (i / 4099) as u8).collect();
    fs::write(&src, &data).unwrap();
    let fcp = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_fcp"));
        c.arg(&src).arg(&dst);
        c
    };

    let mut child = fcp().spawn().unwrap();
    let start = Instant::now();
    while !dst.join("to.bin.fcpart").exists() {
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "không thấy file tạm"
        );
        sleep(Duration::from_millis(1));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(!dst.join("to.bin").exists());

    assert!(fcp().status().unwrap().success());
    assert!(fs::read(dst.join("to.bin")).unwrap() == data);
    assert!(!dst.join("to.bin.fcpart").exists());
}
