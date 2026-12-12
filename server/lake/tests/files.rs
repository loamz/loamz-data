//! A volume is a folder, and a caller's path never leaves it.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicUsize, Ordering};

use loamz_lake::files::{FileError, Volumes};
use tokio::io::AsyncReadExt;

/// A folder of its own for each test: tests run at once, and two can read the same clock.
fn volumes() -> (Volumes, std::path::PathBuf) {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "lake-files-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir); // left by an earlier run with the same process id
    std::fs::create_dir_all(&dir).unwrap();
    (Volumes::new(&dir), dir)
}

async fn put(v: &Volumes, vol: &str, rel: &str, body: &[u8]) -> Result<u64, FileError> {
    let mut up = v.begin_put(vol, rel, 1024).await?;
    up.write(body).await?;
    up.commit().await
}

async fn read(v: &Volumes, vol: &str, rel: &str) -> String {
    let (mut f, _) = v.open(vol, rel).await.unwrap();
    let mut s = String::new();
    f.read_to_string(&mut s).await.unwrap();
    s
}

#[tokio::test]
async fn a_file_can_be_written_read_listed_replaced_and_deleted() {
    let (v, _dir) = volumes();
    assert_eq!(put(&v, "vol-1", "a/b.txt", b"hello").await.unwrap(), 5);
    assert_eq!(read(&v, "vol-1", "a/b.txt").await, "hello");
    put(&v, "vol-1", "a/b.txt", b"hi").await.unwrap();
    assert_eq!(read(&v, "vol-1", "a/b.txt").await, "hi");
    put(&v, "vol-1", "top.txt", b"x").await.unwrap();
    let names: Vec<_> = v
        .list("vol-1")
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.path)
        .collect();
    assert_eq!(names, ["a/b.txt", "top.txt"]);
    v.delete("vol-1", "a/b.txt").await.unwrap();
    assert!(matches!(
        v.open("vol-1", "a/b.txt").await,
        Err(FileError::NotFound)
    ));
}

#[tokio::test]
async fn paths_that_could_leave_the_volume_are_refused() {
    let (v, _dir) = volumes();
    for bad in [
        "../x",
        "a/../x",
        "/abs",
        "a//b",
        "a\\b",
        "",
        ".",
        "a/.upload-1",
        "a/\u{0}b",
    ] {
        assert!(
            matches!(
                put(&v, "vol-1", bad, b"x").await,
                Err(FileError::BadPath(_))
            ),
            "{bad:?} was accepted"
        );
    }
    // A folder is plain segments (`<workspace>/<catalog>/<id>`); nothing that could leave it.
    for bad in ["../v", "a/../b", "a//b", "/a", "a/", "a/.", "a\\b", ""] {
        assert!(
            matches!(put(&v, bad, "f", b"x").await, Err(FileError::BadPath(_))),
            "volume {bad:?} was accepted"
        );
    }
    assert!(
        put(&v, "ws/cat/vol-1", "f", b"x").await.is_ok(),
        "a nested folder is allowed"
    );
}

#[tokio::test]
async fn a_symlink_planted_in_a_volume_is_never_followed() {
    let (v, dir) = volumes();
    put(&v, "vol-1", "ok.txt", b"fine").await.unwrap();
    let secret = dir.join("secret.txt");
    std::fs::write(&secret, "secret").unwrap();
    std::os::unix::fs::symlink(&secret, dir.join("vol-1").join("link")).unwrap();
    std::os::unix::fs::symlink(&dir, dir.join("vol-1").join("dirlink")).unwrap();
    assert!(matches!(
        v.open("vol-1", "link").await,
        Err(FileError::BadPath(_))
    ));
    assert!(matches!(
        v.open("vol-1", "dirlink/secret.txt").await,
        Err(FileError::BadPath(_))
    ));
    assert!(matches!(
        put(&v, "vol-1", "dirlink/new.txt", b"x").await,
        Err(FileError::BadPath(_))
    ));
    assert!(matches!(
        put(&v, "vol-1", "link", b"x").await,
        Err(FileError::BadPath(_))
    ));
    let names: Vec<_> = v
        .list("vol-1")
        .await
        .unwrap()
        .into_iter()
        .map(|e| e.path)
        .collect();
    assert_eq!(names, ["ok.txt"], "links must not be listed");
    assert_eq!(std::fs::read_to_string(&secret).unwrap(), "secret");
}

#[tokio::test]
async fn an_upload_over_the_limit_leaves_nothing_behind() {
    let (v, dir) = volumes();
    let mut up = v.begin_put("vol-1", "big.bin", 4).await.unwrap();
    up.write(b"123").await.unwrap();
    assert!(matches!(up.write(b"45").await, Err(FileError::TooLarge)));
    drop(up);
    assert!(v.list("vol-1").await.unwrap().is_empty());
    assert_eq!(
        std::fs::read_dir(dir.join("vol-1")).unwrap().count(),
        0,
        "temporary file left behind"
    );
}

#[tokio::test]
async fn removing_a_volume_removes_every_file_and_can_be_repeated() {
    let (v, _dir) = volumes();
    put(&v, "vol-1", "a/b/c.txt", b"x").await.unwrap();
    v.remove_volume("vol-1").await.unwrap();
    assert!(!v.exists("vol-1").await.unwrap());
    v.remove_volume("vol-1").await.unwrap();
}

#[tokio::test]
async fn publish_replaces_only_after_temporary_file_is_complete() {
    let (v, _dir) = volumes();
    put(&v, "vol-1", "run/result", b"old").await.unwrap();
    let mut upload = v.begin_put("vol-1", "staging/new", 4).await.unwrap();
    upload.write(b"new").await.unwrap();
    assert_eq!(read(&v, "vol-1", "run/result").await, "old");
    upload.commit().await.unwrap();
    assert_eq!(read(&v, "vol-1", "run/result").await, "old");
    v.publish("vol-1", "staging/new", "run/result")
        .await
        .unwrap();
    assert_eq!(read(&v, "vol-1", "run/result").await, "new");
    assert!(
        v.publish("vol-1", "staging/missing", "run/result")
            .await
            .is_err()
    );
    assert_eq!(read(&v, "vol-1", "run/result").await, "new");
}

#[tokio::test]
async fn publish_refuses_a_symlink_destination() {
    let (v, dir) = volumes();
    put(&v, "vol-1", "staging/new", b"new").await.unwrap();
    let outside = dir.join("outside");
    std::fs::write(&outside, b"outside").unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("vol-1").join("link")).unwrap();
    assert!(matches!(
        v.publish("vol-1", "staging/new", "link").await,
        Err(FileError::BadPath(_))
    ));
    assert_eq!(std::fs::read(&outside).unwrap(), b"outside");
    assert_eq!(read(&v, "vol-1", "staging/new").await, "new");
}
