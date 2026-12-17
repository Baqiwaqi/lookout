use image::RgbImage;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::{Command, Output, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

fn fixture<const N: usize>(decisions: [Value; N]) -> (Command, Receiver<Value>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let (sender, requests) = mpsc::channel();
    std::thread::spawn(move || {
        for decision in decisions {
            let (mut socket, _) = server.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut size = None;
            for line in reader.by_ref().lines() {
                let line = line.unwrap();
                if line.is_empty() {
                    break;
                }
                if let Some(n) = line.to_lowercase().strip_prefix("content-length: ") {
                    size = Some(n.parse::<usize>().unwrap());
                }
            }
            let mut buf = vec![0; size.unwrap()];
            reader.read_exact(&mut buf).unwrap();
            let mut body: Value = serde_json::from_slice(&buf).unwrap();
            sender.send(body["messages"].take()).unwrap();
            let response =
                json!({"choices":[{"message":{"content":decision.to_string()}}]}).to_string();
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                response.len(),
                response
            )
            .unwrap();
        }
    });
    let mut command = Command::new(env!("CARGO_BIN_EXE_lookout"));
    command
        .env_remove("LOOKOUT_API_KEY")
        .env("NO_PROXY", "*")
        .args(["--base-url", &url, "--model", "fixture"]);
    (command, requests)
}

fn chat(command: &mut Command, lines: &str) -> Output {
    let mut child = command
        .arg("--chat")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(lines.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "{result:?}");
    result
}

#[test]
fn png_roundtrip_with_local_chat_endpoint() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.png");
    let output = dir.path().join("marked.png");
    RgbImage::new(80, 80).save(&input).unwrap();
    let (mut command, requests) = fixture([
        json!({"action":"observe"}),
        json!({"action":"point","x":40,"y":40,"text":"Here"}),
    ]);
    let result = command
        .args(["where?", "--image"])
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .output()
        .unwrap();
    assert!(result.status.success(), "{:?}", result);
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        "Here\n(40, 40) in 80 × 80\n"
    );
    assert!(result.stderr.is_empty());
    let first = requests.try_recv().unwrap();
    assert_eq!(first[1]["content"].as_array().unwrap().len(), 1);
    let second = requests.try_recv().unwrap();
    let parts = second[1]["content"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert!(
        parts[1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    let read = |path| image::open(path).unwrap().to_rgb8().get_pixel(52, 40).0;
    assert_eq!(read(input), [0, 0, 0]);
    assert_eq!(read(output), [255, 32, 64]);
}

#[test]
fn chat_sends_only_text_after_a_highlight_and_reports_progress_on_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("input.png");
    RgbImage::new(80, 80).save(&input).unwrap();
    let (mut command, requests) = fixture([
        json!({"action":"observe"}),
        json!({"action":"point","x":40,"y":40,"text":"Search"}),
        json!({"action":"answer","text":"Find files"}),
    ]);
    let result = chat(
        command.args(["--progress", "where?", "--image"]).arg(input),
        "what does it do?\n/quit\nignored\n",
    );
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        "Search\n(40, 40) in 80 × 80\nFind files\n"
    );
    assert_eq!(
        String::from_utf8(result.stderr)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        [
            "Starting turn",
            "Asking model",
            "Reading image",
            "Asking model with image",
            "Turn completed",
            "Starting turn",
            "Asking model",
            "Turn completed",
        ]
    );
    let follow_up = requests.try_iter().nth(2).unwrap();
    assert!(
        follow_up[0]["content"]
            .as_str()
            .unwrap()
            .contains("No image access")
    );
    assert_eq!(
        &follow_up.as_array().unwrap()[1..],
        &[
            json!({"role":"user","content":"where?"}),
            json!({"role":"assistant","content":"Search"}),
            json!({"role":"user","content":[{"type":"text","text":"what does it do?"}]}),
        ]
    );
}

#[test]
fn chat_accepts_stdin_only_and_clears_history_before_the_next_request() {
    let (mut command, requests) = fixture([
        json!({"action":"answer","text":"one"}),
        json!({"action":"answer","text":"two"}),
        json!({"action":"answer","text":"three"}),
        json!({"action":"answer","text":"fresh"}),
    ]);
    let result = chat(&mut command, "first\n\nsecond\nthird\n/clear\nnew\n");
    assert_eq!(result.stdout, b"one\ntwo\nthree\nfresh\n");
    assert!(result.stderr.is_empty());
    let messages: Vec<_> = requests.try_iter().collect();
    assert_eq!(
        &messages[2].as_array().unwrap()[1..],
        &[
            json!({"role":"user","content":"first"}),
            json!({"role":"assistant","content":"one"}),
            json!({"role":"user","content":"second"}),
            json!({"role":"assistant","content":"two"}),
            json!({"role":"user","content":[{"type":"text","text":"third"}]}),
        ]
    );
    assert_eq!(messages[3].as_array().unwrap().len(), 2);
    assert_eq!(messages[3][1]["content"][0]["text"], "new");
}
