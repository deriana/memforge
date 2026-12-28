//! Talks to the server like the program of an agent does.

#[path = "../../memforge-app/tests/common/mod.rs"]
mod common;

use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Write};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use common::{FakePlatform, FakeProcess};
use memforge_core::Result;
use memforge_mcp::{Options, serve};
use serde_json::{Value, json};

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

struct Client {
    platform: Arc<FakePlatform>,
    memory: Arc<FakeProcess>,
    input: Option<PipeWriter>,
    output: BufReader<PipeReader>,
    log: Log,
    server: Option<JoinHandle<Result<()>>>,
    last_id: u64,
}

impl Client {
    /// Process 7 is called `app` and allowed, process 8 is `other` and not.
    fn start(allowed: &[&str], write: bool) -> Self {
        let platform = Arc::new(FakePlatform::default());
        let memory = Arc::new(FakeProcess::new().map(0x1000, vec![0; 0x2000]));
        platform.start(7, 1, Some(memory.clone()));
        platform.start(8, 1, Some(memory.clone()));
        platform.rename(8, "other");
        let options = Options {
            allowed: allowed.iter().map(ToString::to_string).collect(),
            write,
        };
        let (requests, input) = std::io::pipe().unwrap();
        let (output, mut responses) = std::io::pipe().unwrap();
        let log = Log::default();
        let server = std::thread::spawn({
            let (platform, mut log) = (platform.clone(), log.clone());
            move || {
                let requests = BufReader::new(requests);
                serve(&*platform, &options, requests, &mut responses, &mut log)
            }
        });
        Self {
            platform,
            memory,
            input: Some(input),
            output: BufReader::new(output),
            log,
            server: Some(server),
            last_id: 0,
        }
    }

    fn send(&mut self, line: impl ToString) {
        writeln!(self.input.as_mut().unwrap(), "{}", line.to_string()).unwrap();
    }

    fn receive(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn request(&mut self, method: &str, mut params: Value) -> Value {
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        self.last_id += 1;
        let id = self.last_id;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        let response = self.receive();
        assert_eq!(response["id"], id);
        response
    }

    /// The text of a tool and whether it is an error.
    fn call(&mut self, name: &str, arguments: Value) -> (String, bool) {
        let params = json!({ "name": name, "arguments": arguments });
        let response = self.request("tools/call", params);
        let result = &response["result"];
        let text = result["content"][0]["text"].as_str().unwrap().to_owned();
        (text, result["isError"].as_bool().unwrap())
    }

    fn succeed(&mut self, name: &str, arguments: Value) -> Value {
        let (text, is_error) = self.call(name, arguments);
        assert!(!is_error, "{name}: {text}");
        serde_json::from_str(&text).unwrap()
    }

    fn fail(&mut self, name: &str, arguments: Value) -> String {
        let (text, is_error) = self.call(name, arguments);
        assert!(is_error, "{name}: {text}");
        text
    }

    fn value(&self, address: u64) -> i32 {
        use memforge_core::{MemoryAddress, ProcessMemory};
        let mut bytes = [0; 4];
        let address = MemoryAddress::new(address);
        self.memory.read(address, &mut bytes).unwrap();
        i32::from_ne_bytes(bytes)
    }

    fn log(&self) -> String {
        String::from_utf8(self.log.0.lock().unwrap().clone()).unwrap()
    }

    fn stop(&mut self) -> Result<()> {
        self.input = None;
        self.server.take().unwrap().join().unwrap()
    }
}

#[test]
fn a_value_is_found_and_changed() {
    let mut client = Client::start(&["APP"], true);
    client.memory.write(0x1010, &128i32.to_ne_bytes());
    client.memory.write(0x1100, &128i32.to_ne_bytes());
    let listed = client.succeed("list_processes", json!({}));
    assert_eq!(
        listed,
        json!({ "processes": [{ "pid": 7, "name": "app" }] })
    );

    let first = client.succeed(
        "start_scan",
        json!({ "pid": 7, "type": "i32", "condition": "128", "limit": 1 }),
    );
    assert_eq!(first["count"], 2);
    assert_eq!(first["results"].as_array().unwrap().len(), 1);
    let id = first["scan_id"].clone();
    let rest = client.succeed("scan_results", json!({ "scan_id": id, "offset": 1 }));
    assert_eq!(rest["results"][0]["address"], "0x000000001100");
    let end = client.succeed("scan_results", json!({ "scan_id": id, "offset": 2 }));
    assert_eq!(end["results"], json!([]));

    client.memory.write(0x1100, &120i32.to_ne_bytes());
    let next = client.succeed(
        "continue_scan",
        json!({ "scan_id": id, "condition": "decreased by 8" }),
    );
    assert_eq!(next["count"], 1);
    let address = next["results"][0]["address"].clone();

    // The value may have changed since it was found.
    let stale = json!({
        "pid": 7, "address": address, "type": "i32", "expected": "128", "value": "9999",
    });
    assert!(client.fail("write_value", stale).contains("expected"));
    assert_eq!(client.value(0x1100), 120);
    let changed = client.succeed(
        "write_value",
        // Agents write numbers in both ways.
        json!({ "pid": 7, "address": address, "type": "i32", "expected": 120, "value": 9999 }),
    );
    assert_eq!(changed["replaced_by_process"], false);
    assert_eq!(client.value(0x1100), 9999);
    let read = json!({ "pid": 7, "address": address, "type": "i32" });
    assert_eq!(client.succeed("read_value", read)["value"], "9999");

    let log = client.log();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(log.contains("changed i32 at 0x000000001100"), "{log}");
    assert!(!log.contains("9999"), "values do not belong in the log");
    client.stop().unwrap();
}

#[test]
fn a_value_stays_frozen_until_the_client_leaves() {
    let mut client = Client::start(&["7"], true);
    let place = json!({
        "pid": 7, "address": "0x1010", "type": "i32", "value": "5", "interval_ms": 10,
    });
    let id = client.succeed("freeze_value", place.clone())["id"].clone();
    assert!(
        client
            .fail("freeze_value", place.clone())
            .contains("already")
    );
    let wait_for = |client: &Client, value| {
        let started = Instant::now();
        while client.value(0x1010) != value {
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait_for(&client, 5);
    client.memory.write(0x1010, &1i32.to_ne_bytes());
    wait_for(&client, 5);
    assert_eq!(
        client.succeed("list_frozen", json!({}))["frozen"][0]["id"],
        id
    );
    client.succeed("unfreeze_value", json!({ "id": id }));
    assert!(
        !client
            .fail("unfreeze_value", json!({ "id": id }))
            .is_empty()
    );
    assert_eq!(
        client.succeed("list_frozen", json!({}))["frozen"],
        json!([])
    );

    client.succeed("freeze_value", place);
    wait_for(&client, 5);
    client.stop().unwrap();
    client.memory.write(0x1010, &1i32.to_ne_bytes());
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(client.value(0x1010), 1);
}

#[test]
fn other_processes_are_out_of_reach() {
    let mut client = Client::start(&["7"], true);
    let missing = client.fail(
        "read_value",
        json!({ "pid": 9, "address": "0x1010", "type": "i32" }),
    );
    for (tool, arguments) in [
        ("start_scan", json!({ "pid": 8, "type": "i32" })),
        (
            "read_value",
            json!({ "pid": 8, "address": "0x1010", "type": "i32" }),
        ),
        (
            "find_pointer_paths",
            json!({ "pid": 8, "address": "0x1010" }),
        ),
        (
            "write_value",
            json!({ "pid": 8, "address": "0x1010", "type": "i32", "expected": 0, "value": 1 }),
        ),
        (
            "freeze_value",
            json!({ "pid": 8, "address": "0x1010", "type": "i32", "value": 1 }),
        ),
    ] {
        // It must not even tell that the process exists.
        assert_eq!(client.fail(tool, arguments), missing.replace('9', "8"));
    }
    let scan = client.succeed("start_scan", json!({ "pid": 7, "type": "i32" }));

    // Another process took over the pid that was allowed.
    client.platform.stop(7);
    client.platform.start(7, 2, Some(client.memory.clone()));
    assert_eq!(
        client.succeed("list_processes", json!({}))["processes"],
        json!([])
    );
    client.fail(
        "read_value",
        json!({ "pid": 7, "address": "0x1010", "type": "i32" }),
    );
    client.fail(
        "continue_scan",
        json!({ "scan_id": scan["scan_id"], "condition": "unchanged" }),
    );
    assert_eq!(client.value(0x1010), 0);

    let platform = FakePlatform::default();
    for allowed in [vec![], vec![" ".to_owned()], vec!["7".to_owned()]] {
        let options = Options {
            allowed,
            write: false,
        };
        let input = std::io::empty();
        assert!(serve(&platform, &options, input, &mut Vec::new(), &mut Vec::new()).is_err());
    }
}

#[test]
fn changes_have_to_be_allowed() {
    let mut client = Client::start(&["app"], false);
    let listed = client.request("tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap().clone();
    assert_eq!(tools.len(), 6);
    assert!(
        tools
            .iter()
            .all(|tool| tool["annotations"]["readOnlyHint"] == true)
    );
    let write = json!({ "pid": 7, "address": "0x1010", "type": "i32", "expected": 0, "value": 1 });
    assert!(client.fail("write_value", write).contains("--write"));
    assert_eq!(client.value(0x1010), 0);

    let mut client = Client::start(&["app"], true);
    let listed = client.request("tools/list", json!({}));
    let tools = listed["result"]["tools"].as_array().unwrap().clone();
    assert_eq!(tools.len(), 10);
    // Every tool that is offered exists.
    for tool in &tools {
        client.call(tool["name"].as_str().unwrap(), json!({}));
        for name in tool["inputSchema"]["required"].as_array().unwrap() {
            assert!(tool["inputSchema"]["properties"][name.as_str().unwrap()].is_object());
        }
    }
}

#[test]
fn mistakes_are_explained() {
    let mut client = Client::start(&["app"], true);
    for (tool, arguments, reason) in [
        ("start_scan", json!({ "type": "i32" }), "pid"),
        ("start_scan", json!({ "pid": "x", "type": "i32" }), "pid"),
        ("start_scan", json!({ "pid": 7, "type": "int" }), "int"),
        (
            "start_scan",
            json!({ "pid": 7, "type": "i32", "value": 5 }),
            "`value`",
        ),
        (
            "start_scan",
            json!({ "pid": 7, "type": "i32", "condition": "increased" }),
            "earlier",
        ),
        (
            "start_scan",
            json!({ "pid": 7, "type": "i32", "limit": 1000 }),
            "200",
        ),
        (
            "continue_scan",
            json!({ "scan_id": 5, "condition": "5" }),
            "start_scan",
        ),
        (
            "read_value",
            json!({ "pid": 7, "address": "0x9000", "type": "i32" }),
            "read",
        ),
        (
            "read_value",
            json!({ "pid": 7, "address": "x", "type": "i32" }),
            "x",
        ),
        (
            "read_value",
            json!({ "pid": 7, "address": "0x1000", "type": "bytes", "length": 5000 }),
            "4096",
        ),
        (
            "write_value",
            json!({ "pid": 7, "address": "0x1000", "type": "i32", "value": 5 }),
            "expected",
        ),
        (
            "freeze_value",
            json!({ "pid": 7, "address": "0x1000", "type": "i32", "value": 5, "interval_ms": 1 }),
            "10",
        ),
    ] {
        let text = client.fail(tool, arguments.clone());
        assert!(text.contains(reason), "{tool} {arguments}: {text}");
    }
    let bytes = json!({ "pid": 7, "address": "0x1000", "type": "bytes", "length": 3 });
    assert_eq!(client.succeed("read_value", bytes)["type"], "bytes");
    // Only the latest searches are kept.
    let scan = json!({ "pid": 7, "type": "u8", "condition": "5" });
    let ids: Vec<Value> = (0..3)
        .map(|_| client.succeed("start_scan", scan.clone())["scan_id"].clone())
        .collect();
    client.fail("scan_results", json!({ "scan_id": ids[0] }));
    client.succeed("scan_results", json!({ "scan_id": ids[1] }));
}

#[test]
fn both_kinds_of_clients_are_understood() {
    let mut client = Client::start(&["app"], false);
    let found = client.request("server/discover", json!({}))["result"].take();
    assert_eq!(found["resultType"], "complete");
    assert_eq!(found["supportedVersions"], json!(["2026-07-28"]));
    assert!(found["instructions"].as_str().unwrap().contains("--write"));
    let request = |id, method: &str, params: Value| json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
    let version = |version: &str| {
        json!({ "_meta": {
            "io.modelcontextprotocol/protocolVersion": version,
            "io.modelcontextprotocol/clientCapabilities": {},
        } })
    };
    client.send(request(1, "tools/list", version("1900-01-01")));
    let error = client.receive()["error"].take();
    assert_eq!(error["code"], -32022);
    assert_eq!(error["data"]["requested"], "1900-01-01");
    // Neither a version nor a handshake.
    client.send(request(2, "tools/list", json!({})));
    assert_eq!(client.receive()["error"]["code"], -32602);

    for (asked, given) in [("2025-06-18", "2025-06-18"), ("2020-01-01", "2025-11-25")] {
        let params = json!({ "protocolVersion": asked, "capabilities": {}, "clientInfo": {} });
        client.send(request(3, "initialize", params));
        assert_eq!(client.receive()["result"]["protocolVersion"], given);
    }
    client.send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    client.send(request(4, "ping", json!({})));
    assert_eq!(
        client.receive(),
        json!({ "jsonrpc": "2.0", "id": 4, "result": {} })
    );
    client.send(request(5, "tools/list", json!({})));
    assert!(client.receive()["result"].get("resultType").is_none());

    for (line, code) in [
        ("{", -32700),
        ("[]", -32600),
        ("5", -32600),
        (r#"{"jsonrpc":"2.0","id":null,"method":"ping"}"#, -32600),
        (r#"{"jsonrpc":"2.0","id":1,"method":"nothing"}"#, -32601),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"x"}}"#,
            -32602,
        ),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_processes","arguments":5}}"#,
            -32602,
        ),
    ] {
        client.send(line);
        assert_eq!(client.receive()["error"]["code"], code, "{line}");
    }
    client.stop().unwrap();
}

#[test]
fn a_running_scan_can_be_cancelled() {
    let mut client = Client::start(&["app"], true);
    client.memory.slow_down(Duration::from_millis(300));
    let call = |id: &str, name: &str, arguments: Value| {
        json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {
            "name": name, "arguments": arguments, "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
            },
        } })
    };
    client.send(call(
        "scan",
        "start_scan",
        json!({ "pid": 7, "type": "i32" }),
    ));
    let write = json!({ "pid": 7, "address": "0x1010", "type": "i32", "expected": 0, "value": 1 });
    client.send(call("write", "write_value", write));
    for id in ["scan", "write", "unknown"] {
        let params = json!({ "requestId": id });
        client.send(json!({
            "jsonrpc": "2.0", "method": "notifications/cancelled", "params": params,
        }));
    }
    // Only the last request gets an answer.
    client.send(call("last", "list_processes", json!({})));
    assert_eq!(client.receive()["id"], "last");
    assert_eq!(
        client.value(0x1010),
        0,
        "a cancelled change must not happen"
    );
    client.stop().unwrap();
}

#[test]
fn a_change_can_be_cancelled_while_it_is_checked() {
    let mut client = Client::start(&["app"], true);
    // The old value is read first, and that takes this long.
    client.memory.slow_down(Duration::from_secs(1));
    let meta = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let write = json!({ "pid": 7, "address": "0x1010", "type": "i32", "expected": 0, "value": 1 });
    client.send(
        json!({ "jsonrpc": "2.0", "id": "write", "method": "tools/call", "params": {
        "name": "write_value", "arguments": write, "_meta": meta,
    } }),
    );
    std::thread::sleep(Duration::from_millis(200));
    client.send(json!({
        "jsonrpc": "2.0", "method": "notifications/cancelled", "params": { "requestId": "write" },
    }));
    client.succeed("list_processes", json!({}));
    assert_eq!(client.value(0x1010), 0);
    client.stop().unwrap();
}

#[test]
fn an_endless_line_ends_the_connection() {
    let mut client = Client::start(&["app"], false);
    let mut input = client.input.take().unwrap();
    let writer = std::thread::spawn(move || {
        // The server stops reading, so this can fail.
        let _ = input.write_all(&vec![b' '; (1 << 20) + 2]);
    });
    assert_eq!(client.receive()["error"]["code"], -32700);
    client.stop().unwrap();
    writer.join().unwrap();
}
