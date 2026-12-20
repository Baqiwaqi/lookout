use image::RgbImage;
use rustix::{
    net::sockopt::{Timeout, set_socket_timeout},
    process::{Pid, Signal, kill_process},
};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(5);

fn fixture() -> (Command, TcpListener) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    set_socket_timeout(&server, Timeout::Recv, Some(TIMEOUT)).unwrap();
    let url = format!("http://{}/v1", server.local_addr().unwrap());
    let mut command = Command::new(env!("CARGO_BIN_EXE_lookout"));
    command
        .env_remove("LOOKOUT_API_KEY")
        .env("NO_PROXY", "*")
        .args(["--base-url", &url, "--model", "fixture"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    (command, server)
}

struct Request {
    socket: TcpStream,
    messages: Value,
}

impl Request {
    fn reply(mut self, decision: Value) {
        let body = json!({"choices":[{"message":{"content":decision.to_string()}}]}).to_string();
        write!(
            self.socket,
            "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        )
        .unwrap();
    }

    fn answer(self, text: &str) {
        self.reply(json!({"action":"answer","text":text}));
    }

    fn interrupt(mut self, child: &Child) {
        kill_process(Pid::from_child(child), Signal::INT).unwrap();
        let bytes = self
            .socket
            .read(&mut [0])
            .expect("expected the CLI to disconnect");
        assert_eq!(bytes, 0);
    }
}

fn request(server: &TcpListener) -> Request {
    let (socket, _) = server.accept().expect("expected a model request");
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    let mut reader = BufReader::new(&socket);
    for line in reader.by_ref().lines() {
        if line.unwrap().is_empty() {
            break;
        }
    }
    let mut body = serde_json::Deserializer::from_reader(reader)
        .into_iter::<Value>()
        .next()
        .expect("missing request body")
        .unwrap();
    Request {
        socket,
        messages: body["messages"].take(),
    }
}

fn expect_text(server: &TcpListener, question: &str, history: &[(&str, &str)]) -> Request {
    let request = request(server);
    let messages = request.messages.as_array().unwrap();
    let instructions = messages[0]["content"].as_str().unwrap();
    assert!(instructions.contains("No image access"));

    let mut expected = Vec::new();
    for (user, assistant) in history {
        expected.push(json!({"role":"user","content":user}));
        expected.push(json!({"role":"assistant","content":assistant}));
    }
    expected.push(json!({"role":"user","content":[{"type":"text","text":question}]}));
    assert_eq!(&messages[1..], expected);
    request
}

#[cfg(target_os = "linux")]
fn interactive_chat(command: &mut Command) -> (Child, std::fs::File) {
    use rustix::pty::{OpenptFlags, ioctl_tiocgptpeer, openpt, unlockpt};

    let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
    let terminal = openpt(flags).unwrap();
    unlockpt(&terminal).unwrap();
    let input = ioctl_tiocgptpeer(&terminal, flags).unwrap();
    let child = command.arg("--chat").stdin(input).spawn().unwrap();
    (child, terminal.into())
}

fn piped_chat(command: &mut Command, lines: &str) -> Child {
    let mut child = command.arg("--chat").spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(lines.as_bytes()).unwrap();
    child
}

fn generated_png(dir: &Path) -> PathBuf {
    let input = dir.join("input.png");
    RgbImage::new(80, 80).save(&input).unwrap();
    input
}

fn finish(child: Child) -> Output {
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    output
}

#[test]
fn png_roundtrip_with_local_chat_endpoint() {
    let dir = tempfile::tempdir().unwrap();
    let input = generated_png(dir.path());
    let output = dir.path().join("marked.png");
    let (mut command, server) = fixture();
    let child = command
        .args(["where?", "--image"])
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .spawn()
        .unwrap();

    let first = request(&server);
    assert_eq!(first.messages[1]["content"].as_array().unwrap().len(), 1);
    first.reply(json!({"action":"observe"}));

    let second = request(&server);
    let parts = second.messages[1]["content"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert!(
        parts[1]["image_url"]["url"]
            .as_str()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    second.reply(json!({"action":"point","x":40,"y":40,"text":"Here"}));

    let result = finish(child);
    assert_eq!(
        String::from_utf8(result.stdout).unwrap(),
        "Here\n(40, 40) in 80 × 80\n"
    );
    assert!(result.stderr.is_empty());
    let read = |path| image::open(path).unwrap().to_rgb8().get_pixel(52, 40).0;
    assert_eq!(read(input), [0, 0, 0]);
    assert_eq!(read(output), [255, 32, 64]);
}

#[test]
fn chat_sends_only_text_after_a_highlight_and_reports_progress_on_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let input = generated_png(dir.path());
    let (mut command, server) = fixture();
    let child = piped_chat(
        command.args(["--progress", "where?", "--image"]).arg(input),
        "what does it do?\n/quit\nignored\n",
    );
    request(&server).reply(json!({"action":"observe"}));
    request(&server).reply(json!({"action":"point","x":40,"y":40,"text":"Search"}));
    expect_text(&server, "what does it do?", &[("where?", "Search")]).answer("Find files");

    let result = finish(child);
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
}

#[test]
fn chat_accepts_stdin_only_and_clears_history_before_the_next_request() {
    let (mut command, server) = fixture();
    let child = piped_chat(&mut command, "first\n\nsecond\nthird\n/clear\nnew\n");
    expect_text(&server, "first", &[]).answer("one");
    expect_text(&server, "second", &[("first", "one")]).answer("two");
    expect_text(&server, "third", &[("first", "one"), ("second", "two")]).answer("three");
    expect_text(&server, "new", &[]).answer("fresh");
    let result = finish(child);
    assert_eq!(result.stdout, b"one\ntwo\nthree\nfresh\n");
    assert!(result.stderr.is_empty());
}

#[cfg(target_os = "linux")]
#[test]
fn chat_recovers_when_the_opening_image_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.png");
    let (mut command, server) = fixture();
    let (child, mut terminal) = interactive_chat(
        command
            .args(["--progress", "where?", "--image"])
            .arg(missing),
    );
    request(&server).reply(json!({"action":"observe"}));

    writeln!(terminal, "follow up\n/quit").unwrap();
    expect_text(&server, "follow up", &[]).answer("continued");
    let output = finish(child);
    assert_eq!(output.stdout, b"continued\n");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("Reading image"), "{stderr}");
    assert!(stderr.contains("Error: "), "{stderr}");
    assert!(stderr.contains("You> "), "{stderr}");
}

#[cfg(target_os = "linux")]
#[test]
fn interrupting_an_image_question_keeps_history_and_expires_access() {
    let dir = tempfile::tempdir().unwrap();
    let input = generated_png(dir.path());
    let (mut command, server) = fixture();
    let (child, mut terminal) = interactive_chat(command.args(["--progress", "first"]));
    expect_text(&server, "first", &[]).answer("remembered");

    writeln!(terminal, "/image \"{}\" where?", input.display()).unwrap();
    let question = request(&server);
    assert_eq!(question.messages[3]["content"][0]["text"], "where?");
    question.reply(json!({"action":"observe"}));
    let image = request(&server);
    assert_eq!(image.messages[3]["content"][1]["type"], "image_url");
    image.interrupt(&child);

    writeln!(terminal, "follow up\n/quit").unwrap();
    expect_text(&server, "follow up", &[("first", "remembered")]).answer("continued");
    let output = finish(child);
    assert_eq!(output.stdout, b"remembered\ncontinued\n");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(stderr.matches("Turn cancelled").count(), 1);
    assert!(stderr.contains("Turn cancelled\nYou> "), "{stderr}");
}

#[cfg(target_os = "linux")]
#[test]
fn opening_and_subsequent_questions_can_be_cancelled_without_progress() {
    let (mut command, server) = fixture();
    let (child, mut terminal) = interactive_chat(command.arg("opening"));
    expect_text(&server, "opening", &[]).interrupt(&child);
    writeln!(terminal, "second").unwrap();
    expect_text(&server, "second", &[]).interrupt(&child);
    writeln!(terminal, "third").unwrap();
    expect_text(&server, "third", &[]).answer("done");
    writeln!(terminal, "/quit").unwrap();
    let output = finish(child);
    assert_eq!(output.stdout, b"done\n");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(stderr.matches("Turn cancelled").count(), 2);
    assert!(!stderr.contains("Starting turn"));
}

#[test]
fn interrupt_exits_single_question_and_piped_chat() {
    for piped in [false, true] {
        let (mut command, server) = fixture();
        let child = if piped {
            piped_chat(&mut command, "first\nsecond\n")
        } else {
            command.arg("first").spawn().unwrap()
        };
        expect_text(&server, "first", &[]).interrupt(&child);
        let output = child.wait_with_output().unwrap();
        assert!(!output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty());
        assert_eq!(output.stderr, b"Error: Cancelled\n");
    }
}

#[test]
fn an_open_step_is_reported_as_not_carried_out() {
    let dir = tempfile::tempdir().unwrap();
    let input = generated_png(dir.path());
    let (mut command, server) = fixture();
    let child = command
        .args(["Open Chrome", "--image"])
        .arg(&input)
        .spawn()
        .unwrap();
    request(&server).reply(json!({"action":"open","application":"Chrome"}));
    let result = child.wait_with_output().unwrap();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
    assert_eq!(
        String::from_utf8(result.stderr).unwrap(),
        "Error: Opening an application requires a task\n"
    );
}
