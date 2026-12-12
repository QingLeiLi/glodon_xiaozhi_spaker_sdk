use futures_util::future::BoxFuture;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};
use std::time::Duration;
use xiaoai_device::{
    backend::{parse_volume, Backend, MockBackend},
    config::DeviceConfig,
    device::Device,
    engine::Engine,
    protocol::{ApiError, ControlRequest, Operation, Reply, Status},
};

#[derive(Default)]
struct RecordingBackend {
    calls: Mutex<Vec<u8>>,
    active: AtomicUsize,
    peak: AtomicUsize,
    delay_ms: u64,
}
struct Active<'a>(&'a AtomicUsize);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
impl Backend for RecordingBackend {
    fn name(&self) -> &'static str {
        "recording"
    }
    fn available(&self, op: &Operation) -> Result<(), ApiError> {
        if matches!(op, Operation::LedHide(255)) {
            Err(ApiError::new("CAPABILITY_UNAVAILABLE", "test unavailable"))
        } else {
            Ok(())
        }
    }
    fn execute<'a>(&'a self, op: &'a Operation) -> BoxFuture<'a, Result<Value, ApiError>> {
        Box::pin(async move {
            let value = match op {
                Operation::VolumeSet(v) => *v,
                Operation::Stop => 0,
                _ => 1,
            };
            self.calls.lock().unwrap().push(value);
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(active, Ordering::SeqCst);
            let _guard = Active(&self.active);
            if value == 13 {
                return Err(ApiError::new("DEVICE_COMMAND_FAILED", "injected failure"));
            }
            if !matches!(op, Operation::Stop) {
                tokio::time::sleep(Duration::from_millis(
                    self.delay_ms + u64::from(10 - value.min(10)),
                ))
                .await;
            }
            Ok(json!({"value":value}))
        })
    }
}
fn command(id: &str, value: u8) -> Value {
    json!({"id":id,"capability":"volume","action":"set","params":{"value":value}})
}
async fn submit(engine: &Arc<Engine>, value: Value) -> Reply {
    engine.submit(ControlRequest::parse(value).unwrap()).await
}

#[tokio::test]
async fn validates_whole_batch_before_side_effects() {
    let backend = Arc::new(RecordingBackend::default());
    let engine = Engine::new(backend.clone());
    let result = submit(
        &engine,
        json!({"commands":[command("a",8),command("b",101)]}),
    )
    .await;
    assert_eq!(result.status, Status::Failed);
    assert!(backend.calls.lock().unwrap().is_empty());
    let result=submit(&engine,json!({"commands":[command("a",8),{"id":"b","capability":"led","action":"hide","params":{"effect_id":255}}]})).await;
    assert_eq!(result.error.unwrap().code, "CAPABILITY_UNAVAILABLE");
    assert!(backend.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn sequential_stop_and_continue_report_each_result() {
    for (policy, expected) in [("stop", vec![1, 13]), ("continue", vec![1, 13, 3])] {
        let backend = Arc::new(RecordingBackend::default());
        let engine = Engine::new(backend.clone());
        let result = submit(
            &engine,
            json!({"on_error":policy,"commands":[command("a",1),command("b",13),command("c",3)]}),
        )
        .await;
        assert_eq!(result.status, Status::PartialFailed);
        assert_eq!(*backend.calls.lock().unwrap(), expected);
        let results = result.results.unwrap();
        assert_eq!(results[0].status, Status::Completed);
        assert_eq!(results[1].status, Status::Failed);
        assert_eq!(
            results[2].status,
            if policy == "stop" {
                Status::Skipped
            } else {
                Status::Completed
            }
        );
    }
}

#[tokio::test]
async fn parallel_has_bounded_concurrency_and_preserves_response_order() {
    let backend = Arc::new(RecordingBackend {
        delay_ms: 10,
        ..Default::default()
    });
    let engine = Engine::new(backend.clone());
    let commands: Vec<_> = (1..=10).map(|v| command(&v.to_string(), v)).collect();
    let result = submit(&engine, json!({"execution":"parallel","commands":commands})).await;
    assert_eq!(result.status, Status::Completed);
    assert_eq!(backend.peak.load(Ordering::SeqCst), 4);
    for (i, r) in result.results.unwrap().iter().enumerate() {
        assert_eq!(r.id, (i + 1).to_string());
    }
}

#[tokio::test]
async fn parallel_stop_drains_inflight_and_skips_unstarted_commands() {
    let backend = Arc::new(RecordingBackend {
        delay_ms: 20,
        ..Default::default()
    });
    let engine = Engine::new(backend.clone());
    let mut commands = vec![command("failure", 13)];
    commands.extend((1..=8).map(|v| command(&v.to_string(), v)));
    let result = submit(&engine, json!({"execution":"parallel","commands":commands})).await;
    let calls = backend.calls.lock().unwrap();
    assert!(calls.len() <= 4);
    let results = result.results.unwrap();
    assert!(results[4..].iter().all(|r| r.status == Status::Skipped));
    assert_eq!(backend.active.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn rejected_duplicate_ids_and_empty_batch_do_not_execute() {
    let backend = Arc::new(RecordingBackend::default());
    let engine = Engine::new(backend.clone());
    for value in [
        json!({"commands":[]}),
        json!({"commands":[command("same",1),command("same",2)]}),
    ] {
        assert_eq!(
            submit(&engine, value).await.error.unwrap().code,
            "INVALID_REQUEST"
        );
    }
    assert!(backend.calls.lock().unwrap().is_empty());
}

#[tokio::test]
async fn async_result_is_queryable_when_finished_event_arrives() {
    let engine = Engine::new(Arc::new(MockBackend::default()));
    let mut events = engine.subscribe();
    let accepted = submit(
        &engine,
        json!({"capability":"speech","action":"speak","params":{"text":"test"},"wait":"accepted"}),
    )
    .await;
    assert_eq!(accepted.status, Status::Accepted);
    let op = accepted.data.unwrap()["operation_id"]
        .as_str()
        .unwrap()
        .to_owned();
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let event = events.recv().await.unwrap();
            if event["type"] == "operation.finished" {
                break;
            }
        }
    })
    .await
    .unwrap();
    let result = submit(
        &engine,
        json!({"capability":"operation","action":"get","params":{"operation_id":op}}),
    )
    .await;
    assert_eq!(result.data.unwrap()["status"], "completed");
}

#[tokio::test]
async fn async_batch_retains_order_and_final_results() {
    let backend = Arc::new(RecordingBackend::default());
    let engine = Engine::new(backend.clone());
    let accepted = submit(
        &engine,
        json!({"wait":"accepted","commands":[command("a",1),command("b",2)]}),
    )
    .await;
    let op = accepted.data.unwrap()["operation_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let result = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let r = submit(
                &engine,
                json!({"capability":"operation","action":"get","params":{"operation_id":op}}),
            )
            .await;
            if r.data.as_ref().unwrap()["status"] == "completed" {
                break r;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(result.data.unwrap()["results"][1]["id"], "b");
    assert_eq!(*backend.calls.lock().unwrap(), vec![1, 2]);
}

#[tokio::test]
async fn timeout_cancels_work_and_releases_capacity() {
    let backend = Arc::new(RecordingBackend {
        delay_ms: 200,
        ..Default::default()
    });
    let engine = Engine::new(backend.clone());
    let mut c = command("slow", 1);
    c["timeout_ms"] = json!(5);
    assert_eq!(submit(&engine, c).await.error.unwrap().code, "TIMEOUT");
    assert_eq!(backend.active.load(Ordering::SeqCst), 0);
    assert_eq!(
        submit(&engine, command("later", 2)).await.status,
        Status::Completed
    );
}

#[tokio::test]
async fn stop_bypasses_full_request_and_command_slots() {
    let backend = Arc::new(RecordingBackend {
        delay_ms: 500,
        ..Default::default()
    });
    let engine = Engine::new(backend.clone());
    let mut jobs = Vec::new();
    for i in 0..16 {
        let engine = engine.clone();
        jobs.push(tokio::spawn(async move {
            submit(&engine, command(&i.to_string(), 1)).await
        }));
    }
    tokio::time::sleep(Duration::from_millis(30)).await;
    let result = tokio::time::timeout(
        Duration::from_millis(150),
        submit(&engine, json!({"capability":"playback","action":"stop"})),
    )
    .await
    .unwrap();
    assert_eq!(result.status, Status::Completed);
    engine.shutdown();
    for job in jobs {
        job.await.unwrap();
    }
}

#[tokio::test]
async fn duck_is_idempotent_and_explicit_volume_wins() {
    let engine = Engine::new(Arc::new(MockBackend::default()));
    submit(&engine, command("start", 60)).await;
    for _ in 0..2 {
        submit(&engine, json!({"capability":"volume","action":"duck"})).await;
    }
    submit(&engine, json!({"capability":"volume","action":"unduck"})).await;
    assert_eq!(
        submit(&engine, json!({"capability":"volume","action":"get"}))
            .await
            .data
            .unwrap()["value"],
        60
    );
    submit(&engine, json!({"capability":"volume","action":"duck"})).await;
    submit(&engine, command("override", 40)).await;
    submit(&engine, json!({"capability":"volume","action":"unduck"})).await;
    assert_eq!(
        submit(&engine, json!({"capability":"volume","action":"get"}))
            .await
            .data
            .unwrap()["value"],
        40
    );
}

#[test]
fn protocol_rejects_ambiguous_or_unknown_fields() {
    for bad in [
        json!({"commands":[],"capability":"volume","action":"get"}),
        json!({"capability":"volume","action":"get","wait":"forever"}),
    ] {
        assert!(ControlRequest::parse(bad).is_err());
    }
    for params in [
        json!({"value":-1}),
        json!({"value":101}),
        json!({"value":20,"shell":"oops"}),
    ] {
        let r =
            ControlRequest::parse(json!({"capability":"volume","action":"set","params":params}))
                .unwrap();
        let ControlRequest::Single(c) = r else {
            panic!()
        };
        assert!(c.validate().is_err());
    }
    assert_eq!(
        parse_volume("Front Left: Playback 70 [35%] [on]").unwrap(),
        35
    );
    assert!(parse_volume("error: no mixer").is_err());
}

#[tokio::test]
async fn upstream_template_quotes_text_without_shell_expansion() {
    let config = DeviceConfig {
        tts_command: "printf '%s' {text}".into(),
        ..Default::default()
    };
    let device = Device::new(config);
    device
        .speak("hello 'quoted' $(exit 9); `exit 8`\nsecond line")
        .await
        .unwrap();
}

#[tokio::test]
async fn shell_cancellation_kills_descendants() {
    let path = std::env::temp_dir().join(format!(
        "xiaoai-process-test-{}",
        xiaoai_device::protocol::new_id()
    ));
    let script = format!(
        "(sleep 0.3; touch {}) & wait",
        shell_words::quote(path.to_str().unwrap())
    );
    let result = tokio::time::timeout(
        Duration::from_millis(30),
        xiaoai_device::shell::run_shell(&script),
    )
    .await;
    assert!(result.is_err());
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!path.exists(), "descendant survived cancelled shell");
}

#[tokio::test]
async fn master_volume_and_playback_duck_are_independent() {
    let engine = Engine::new(Arc::new(MockBackend::default()));
    submit(&engine, command("master", 70)).await;
    submit(
        &engine,
        json!({"capability":"volume","action":"set","params":{"value":60,"channel":"playback"}}),
    )
    .await;
    for _ in 0..2 {
        submit(&engine, json!({"capability":"volume","action":"duck"})).await;
    }
    assert_eq!(
        submit(&engine, json!({"capability":"volume","action":"get"}))
            .await
            .data
            .unwrap()["value"],
        70
    );
    assert_eq!(
        submit(
            &engine,
            json!({"capability":"volume","action":"get","params":{"channel":"playback"}})
        )
        .await
        .data
        .unwrap()["value"],
        25
    );
    submit(&engine, json!({"capability":"volume","action":"unduck"})).await;
    assert_eq!(
        submit(
            &engine,
            json!({"capability":"volume","action":"get","params":{"channel":"playback"}})
        )
        .await
        .data
        .unwrap()["value"],
        60
    );
}

#[test]
fn stock_tts_preserves_quotes_backslashes_newlines_and_option_prefixes() {
    for original in [
        "你好 \"朋友\"",
        "line one\nline two",
        r"C:\audio\file",
        "--help",
        "$(exit 9)",
    ] {
        let escaped = xiaoai_device::backend::encode_stock_tts(original);
        assert!(!escaped.starts_with('-'));
        let payload = format!("{{\"text\":\"{escaped}\",\"save\":1}}");
        assert_eq!(
            serde_json::from_str::<Value>(&payload).unwrap()["text"],
            original
        );
    }
}

#[tokio::test]
async fn adapted_device_propagates_failure_instead_of_success() {
    let device = Device::new(DeviceConfig {
        tts_command: "exit 7 # {text}".into(),
        led_enabled: false,
        ..Default::default()
    });
    assert!(device.speak("test").await.is_err());
    assert!(device.show_led(3).await.is_err());
    assert!(device.shut_led(3).await.is_err());
}

#[tokio::test]
async fn accepted_subcommands_do_not_pin_finished_batch_records_forever() {
    let engine = Engine::new(Arc::new(MockBackend::default()));
    let mut events = engine.subscribe();
    for _ in 0..140 {
        let reply=submit(&engine,json!({"wait":"accepted","commands":[{"capability":"volume","action":"set","params":{"value":30},"wait":"accepted"}]})).await;
        assert_eq!(reply.status, Status::Accepted);
        let key = reply.data.unwrap()["operation_id"]
            .as_str()
            .unwrap()
            .to_owned();
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let event = events.recv().await.unwrap();
                if event["type"] == "operation.finished" && event["operation_id"] == key {
                    assert_eq!(event["result"]["status"], "accepted");
                    break;
                }
            }
        })
        .await
        .unwrap();
    }
}

#[test]
fn audio_takeover_disables_native_assistant_but_keeps_hardware_mic_control() {
    let backend = xiaoai_device::backend::NativeBackend::new(xiaoai_device::config::Config {
        native_voice_control_enabled: false,
        ..Default::default()
    });
    let error = backend.available(&Operation::Wake(true)).unwrap_err();
    assert!(error.message.contains("native voice controls disabled"));
    if let Err(error) = backend.available(&Operation::MicSet(false)) {
        assert!(
            !error.message.contains("native voice controls disabled"),
            "hardware microphone switch was hidden by assistant mode"
        );
    }
}

#[tokio::test]
async fn named_pcm_streams_stop_independently_and_do_not_mix_with_legacy() {
    let engine = Engine::new(Arc::new(MockBackend::default()));
    let start = |stream: &str, pcm: &str| {
        serde_json::from_value::<ControlRequest>(json!({"capability":"pcm","action":"start","params":{"stream":stream,"pcm":pcm,"channels":1,"bits_per_sample":16,"sample_rate":48000,"period_size":960,"buffer_size":9600}})).unwrap()
    };
    assert_eq!(
        engine.submit(start("music", "default")).await.status,
        Status::Completed
    );
    assert_eq!(
        engine.submit(start("voice", "notify")).await.status,
        Status::Completed
    );
    assert_eq!(
        engine
            .submit(start("main", "default"))
            .await
            .error
            .unwrap()
            .code,
        "RESOURCE_BUSY"
    );
    let stop: ControlRequest = serde_json::from_value(
        json!({"capability":"pcm","action":"stop","params":{"stream":"voice"}}),
    )
    .unwrap();
    assert_eq!(engine.submit(stop).await.status, Status::Completed);
    for (stream, ok) in [("music", true), ("voice", false)] {
        let request=serde_json::from_value(json!({"capability":"pcm","action":"write","params":{"stream":stream,"data_base64":"AAAAAA=="}})).unwrap();
        assert_eq!(engine.submit(request).await.status == Status::Completed, ok);
    }
    let stop_all =
        serde_json::from_value(json!({"capability":"playback","action":"stop"})).unwrap();
    assert_eq!(engine.submit(stop_all).await.status, Status::Completed);
    assert_eq!(
        engine.submit(start("main", "default")).await.status,
        Status::Completed
    );
    assert_eq!(
        engine
            .submit(start("voice", "notify"))
            .await
            .error
            .unwrap()
            .code,
        "RESOURCE_BUSY"
    );
}

#[test]
fn pcm_stream_routes_are_whitelisted() {
    for (stream, pcm) in [
        ("voice", "default"),
        ("music", "notify"),
        ("voice", "hw:0,2"),
        ("other", "default"),
    ] {
        let request:ControlRequest=serde_json::from_value(json!({"capability":"pcm","action":"start","params":{"stream":stream,"pcm":pcm,"channels":1,"bits_per_sample":16,"sample_rate":48000,"period_size":960,"buffer_size":9600}})).unwrap();
        let ControlRequest::Single(command) = request else {
            panic!()
        };
        assert!(command.validate().is_err());
    }
}
