use super::catalog::Model;
use reqwest::Client;
use sha2::{Digest, Sha256};
use std::{path::Path, time::Duration};
use tokio::{fs, io::AsyncWriteExt};

const NETWORK: &str = "Download failed. Check your connection and try again.";
const STORAGE: &str = "Could not save this model. Check available disk space.";
const INVALID: &str = "The downloaded model failed verification.";

pub(crate) async fn install(
    root: &Path,
    model: &Model,
    progress: impl Fn(u32),
) -> Result<(), &'static str> {
    let client = Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(600))
        .build()
        .map_err(|_| NETWORK)?;
    let response = client.get(model.url).send().await.map_err(|_| NETWORK)?;
    save(root, model, response, progress).await
}

async fn save(
    root: &Path,
    model: &Model,
    response: reqwest::Response,
    progress: impl Fn(u32),
) -> Result<(), &'static str> {
    let mut response = response.error_for_status().map_err(|_| NETWORK)?;
    fs::create_dir_all(root).await.map_err(|_| STORAGE)?;
    let staging = tempfile::NamedTempFile::new_in(root).map_err(|_| STORAGE)?;
    let (file, pending) = staging.into_parts();
    let mut file = fs::File::from_std(file);
    let mut digest = Sha256::new();
    let mut written = 0_u64;
    let size = u64::from(model.bytes);
    let mut percent = 0;
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        written += u64::try_from(chunk.len()).map_err(|_| INVALID)?;
        if written > size {
            return Err(INVALID);
        }
        digest.update(&chunk);
        file.write_all(&chunk).await.map_err(|_| STORAGE)?;
        let current = u32::try_from(written * 100 / size).map_err(|_| INVALID)?;
        if current > percent {
            progress(current);
            percent = current;
        }
    }
    file.flush().await.map_err(|_| STORAGE)?;
    let mut hash = String::new();
    for byte in digest.finalize() {
        use std::fmt::Write;
        write!(hash, "{byte:02x}").unwrap();
    }
    if written != size || hash != model.sha256 {
        return Err(INVALID);
    }
    pending.persist(model.path(root)).map_err(|_| STORAGE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    #[tokio::test]
    async fn only_a_complete_verified_download_becomes_available() {
        for file in ["ggml-fixture.bin", "fixture-Q8_0.gguf"] {
            let root = tempfile::tempdir().unwrap();
            let model = Model {
                id: "fixture",
                name: "Test",
                file,
                url: "https://huggingface.co/example/repo/resolve/rev/file",
                bytes: 3,
                sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            };
            for body in ["ab", "bad", "abcd", "abc"] {
                let server = TcpListener::bind("127.0.0.1:0").unwrap();
                let url = format!("http://{}", server.local_addr().unwrap());
                let response = std::thread::spawn(move || {
                    let (mut client, _) = server.accept().unwrap();
                    let _ = client.read(&mut [0; 1024]).unwrap();
                    write!(
                        client,
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .unwrap();
                });
                let result = save(
                    root.path(),
                    &model,
                    reqwest::get(url).await.unwrap(),
                    |_| {},
                )
                .await;
                response.join().unwrap();
                assert_eq!(result.is_ok(), body == "abc");
                assert_eq!(model.installed(root.path()), body == "abc");
                assert_eq!(root.path().join(file).is_file(), body == "abc");
                assert_eq!(
                    root.path().read_dir().unwrap().count(),
                    usize::from(body == "abc")
                );
            }
        }
    }
}
