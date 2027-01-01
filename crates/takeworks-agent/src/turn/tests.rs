use super::*;

/// What the Python runner showed for each activity.
fn shown(activity: Activity) -> &'static str {
    match activity {
        Activity::Draws => "Vẽ và viết chuyển động",
        Activity::Edits => "Sửa cảnh",
        Activity::TakesPhotos => "Chụp thử để tự soi",
        Activity::LooksAtPhotos => "Xem lại khung hình",
        Activity::ReadsStyle => "Xem lại phong cách mẫu",
        Activity::ReadsTiming => "Đọc lời và giờ từng chữ",
        Activity::ReadsPage => "Đọc lại bản dựng",
        Activity::Waits => "Model đang bận, thử lại",
    }
}

fn read(reader: &mut dyn Reader, lines: &str) -> Vec<Event> {
    let mut events = Vec::new();
    lines.lines().for_each(|line| reader.read(&serde_json::from_str(line).unwrap(), &mut events));
    events
}

#[test]
fn a_real_agy_log_reads_as_before() {
    let expected: Value = serde_json::from_str(include_str!("../../tests/fixtures/agy.json")).unwrap();
    let mut reader = agy::Agy::new(false);
    let events = read(&mut reader, include_str!("../../tests/fixtures/agy.jsonl"));
    let (mut steps, mut said, mut tokens) = (Vec::new(), Vec::<String>::new(), 0);
    for event in events {
        match event {
            Event::Does(activity) => steps.push(shown(activity)),
            Event::Speaks => said.push(String::new()),
            Event::Words(words) => said.last_mut().unwrap().push_str(&words),
            Event::Used(usage) => tokens += usage.tokens,
            _ => {}
        }
    }
    assert_eq!(serde_json::json!(steps), expected["steps"]);
    assert_eq!(serde_json::json!(said), expected["said"]);
    assert_eq!(serde_json::json!(tokens), expected["tokens"]);
    assert_eq!(reader.answer().unwrap(), expected["answer"].as_str().unwrap());
    assert_eq!(reader.session(), expected["session"].as_str());
}

#[test]
fn codex_reports_are_understood() {
    let mut reader = codex::Codex::new(true);
    let events = read(
        &mut reader,
        r#"{"type":"thread.started","thread_id":"t-1"}
{"type":"item.started","item":{"type":"command_execution","command":"sed -i s/a/b/ index.html"}}
{"type":"item.started","item":{"type":"command_execution","command":"./tw photo 1,2"}}
{"type":"item.started","item":{"type":"command_execution","command":"./tw run status"}}
{"type":"item.completed","item":{"type":"agent_message","text":"Done."}}
{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":60,"output_tokens":5}}"#,
    );
    assert_eq!(
        events,
        [
            Event::Does(Activity::Edits),
            Event::Does(Activity::TakesPhotos),
            Event::Speaks,
            Event::Words("Done.".into()),
            Event::Spoke,
            Event::Used(Usage { tokens: 45, dollars: 0.0 }),
        ]
    );
    assert_eq!((reader.answer(), reader.session()), (Ok("Done.".into()), Some("t-1")));
    let mut broken = codex::Codex::new(false);
    read(&mut broken, r#"{"type":"turn.failed","error":{"message":"No credits"}}"#);
    assert_eq!(broken.answer(), Err(Failure::Said("No credits".into())));
}

#[test]
fn claude_reports_are_understood() {
    let mut reader = claude::Claude::new(false, 0.5);
    let events = read(
        &mut reader,
        r#"{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"Write"}}}
{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","delta":{"type":"input_json_delta","partial_json":"{\"content"}}}
{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Write","input":{"file_path":"/v/web/index.html"}}]}}
{"type":"user","message":{}}
{"type":"stream_event","parent_tool_use_id":"x","event":{"type":"content_block_start","content_block":{"type":"text"}}}
{"type":"result","is_error":false,"result":" Done. ","session_id":"s","total_cost_usd":0.75}"#,
    );
    assert_eq!(
        events,
        [
            Event::Writes,
            Event::Piece("{\"content".into()),
            Event::Does(Activity::Draws),
            Event::Wrote,
            Event::Used(Usage { tokens: 0, dollars: 0.25 }),
        ]
    );
    assert_eq!(reader.answer(), Ok("Done.".into()));
}

#[test]
fn an_api_key_has_a_limit() {
    let mut reader = api::Api::new(false);
    read(&mut reader, r#"{"t":"error","text":"TRAN"}"#);
    assert_eq!(reader.answer(), Err(Failure::BudgetReached));
}

/// Stand-ins for the agents.
#[cfg(unix)]
mod programs {
    use std::{os::unix::fs::PermissionsExt, sync::Arc};

    use super::*;

    struct Desk {
        root: tempfile::TempDir,
        task: Task,
    }

    impl Desk {
        fn new(agent: AgentId, script: &str) -> Self {
            let root = tempfile::tempdir().unwrap();
            let program = root.path().join(agent.program());
            std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            let folder = root.path().join("web");
            std::fs::create_dir(&folder).unwrap();
            let task = Task {
                agent,
                model: "model".into(),
                effort: String::new(),
                folder: Some(folder),
                may_edit: true,
                may_search: false,
                search_path: format!("{}:/usr/bin:/bin", root.path().display()),
                environment: Vec::new(),
                program: "./tw".into(),
                patience: Duration::from_secs(20),
                logs: Some(root.path().join("logs")),
                spent: 0.0,
                price: Price::default(),
            };
            Self { root, task }
        }

        async fn run(&self, inbox: &Inbox) -> (Result<Answer, TurnError>, Vec<Event>) {
            let mut events = Vec::new();
            let result = run(&self.task, "Draw a cat.", None, inbox, &mut |event| events.push(event)).await;
            (result, events)
        }

        fn file(&self, name: &str) -> String {
            std::fs::read_to_string(self.root.path().join(name)).unwrap_or_default()
        }
    }

    const CLAUDE: &str = r#"while read -r line; do echo "$line" >> ../heard; echo '{"type":"result","result":"Done.","session_id":"s"}'; done"#;

    #[tokio::test]
    async fn headless_clis_receive_stdin_and_return_their_session() {
        for (agent, response) in [
            (AgentId::Grok, r#"{"text":"cat","sessionId":"g1"}"#),
            (AgentId::Cursor, r#"{"type":"result","result":"cat","session_id":"c1"}"#),
        ] {
            let desk = Desk::new(agent, &format!("grep -q 'Draw a cat' || exit 1\necho '{response}'"));
            let (answer, _) = desk.run(&Inbox::default()).await;
            let answer = answer.unwrap();
            assert_eq!(answer.text, "cat");
            assert_eq!(answer.session.as_deref(), Some(if agent == AgentId::Grok { "g1" } else { "c1" }));
        }
    }

    #[tokio::test]
    async fn claude_hears_messages_until_nothing_more_can_come() {
        let desk = Desk::new(AgentId::Claude, CLAUDE);
        let inbox = Arc::new(Inbox::default());
        assert!(inbox.hold());
        let other = inbox.clone();
        let user = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            assert!(other.send("Make it blue.".into()));
            other.release();
        });
        let (result, events) = desk.run(&inbox).await;
        user.await.unwrap();
        assert_eq!(result.unwrap().text, "Done.");
        let heard = desk.file("heard");
        assert!(
            heard.contains("Draw a cat.") && heard.contains("Make it blue.") && heard.lines().count() == 2,
            "{heard}"
        );
        assert!(events.contains(&Event::Answered("Done.".into())));
        assert!(!inbox.send("Too late".into()) && !inbox.hold());
        assert_eq!(desk.file("logs/claude.jsonl").lines().count(), 2);
    }

    #[tokio::test]
    async fn claude_answers_twice_when_a_message_comes_early() {
        let desk = Desk::new(AgentId::Claude, CLAUDE);
        let inbox = Inbox::default();
        inbox.send("Make it blue.".into());
        let (result, events) = desk.run(&inbox).await;
        assert!(result.is_ok() && events.contains(&Event::Answered("Done.".into())), "{events:?}");
        assert_eq!(desk.file("heard").lines().count(), 2);
    }

    #[tokio::test]
    async fn the_others_get_messages_in_a_new_turn() {
        let script = r#"echo "$@" >> ../asked; cat >> ../heard
echo '{"type":"thread.started","thread_id":"t-9"}'
echo '{"type":"item.completed","item":{"type":"agent_message","text":"Done."}}'
echo '{"type":"turn.completed"}'"#;
        let desk = Desk::new(AgentId::Codex, script);
        let inbox = Inbox::default();
        inbox.send("Make it blue.".into());
        let answer = desk.run(&inbox).await.0.unwrap();
        assert_eq!(answer.session.as_deref(), Some("t-9"));
        assert_eq!(desk.file("heard"), "Draw a cat.Make it blue.");
        let asked = desk.file("asked");
        assert!(asked.contains("workspace-write") && asked.lines().nth(1).unwrap().ends_with("t-9 -"), "{asked}");
    }

    #[tokio::test]
    async fn what_was_blocked_is_in_the_log() {
        let script = r#"cat > /dev/null; printf '%05000d exec_command failed: "blocked by policy"\n' 0 >&2
echo '{"type":"item.completed","item":{"type":"agent_message","text":"I could not write."}}'
echo '{"type":"turn.completed"}'"#;
        let desk = Desk::new(AgentId::Codex, script);
        assert_eq!(desk.run(&Inbox::default()).await.0.unwrap().text, "I could not write.");
        let log = desk.file("logs/codex.jsonl");
        let last: serde_json::Value = serde_json::from_str(log.lines().last().unwrap()).unwrap();
        let text = last["text"].as_str().unwrap();
        assert!(last["type"] == "stderr" && text.ends_with(r#"failed: "blocked by policy""#), "{log}");
        assert_eq!((text.len(), log.lines().count()), (4000, 3));
    }

    #[tokio::test]
    async fn agy_goes_on_after_a_blocked_command() {
        let script = r#"echo '{"event":"init","conversation_id":"c-1"}'
if [ -f ../asked ]; then echo '{"event":"result","result":{"status":"SUCCESS","response":"Done."}}'
else echo '{"event":"result","result":{"status":"SUCCESS","response":"","denied_actions":[{"action":"command"}]}}'; fi
printf '%s ' "$@" >> ../asked"#;
        let desk = Desk::new(AgentId::Agy, script);
        assert_eq!(desk.run(&Inbox::default()).await.0.unwrap().text, "Done.");
        let asked = desk.file("asked");
        assert!(asked.contains("--conversation c-1") && asked.contains(agy::GO_ON), "{asked}");
        assert!(asked.contains("--sandbox"));
    }

    #[tokio::test]
    async fn failures_say_why() {
        let desk = Desk::new(AgentId::Agy, "echo 'please sign in' >&2; exit 3");
        let error = desk.run(&Inbox::default()).await.0.unwrap_err();
        assert!(error.to_string().ends_with("please sign in"), "{error}");
    }

    #[tokio::test]
    async fn a_late_or_dropped_agent_is_stopped_with_what_it_started() {
        let script = "(sleep 2; touch ../alive) & sleep 30";
        let mut late = Desk::new(AgentId::Codex, script);
        late.task.patience = Duration::from_millis(300);
        assert!(matches!(late.run(&Inbox::default()).await.0, Err(TurnError::TooSlow(_))));
        let dropped = Desk::new(AgentId::Codex, script);
        let inbox = Inbox::default();
        assert!(tokio::time::timeout(Duration::from_millis(300), dropped.run(&inbox)).await.is_err());
        tokio::time::sleep(Duration::from_millis(2300)).await;
        assert!(!late.root.path().join("alive").exists() && !dropped.root.path().join("alive").exists());
    }
}
