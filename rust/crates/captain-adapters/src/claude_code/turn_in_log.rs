//! A turn that ended without its `Stop` hook, read in the transcript. With no open file left on the
//! computer Claude Code starts no hook (2.1.358, `undefined is not an object`), and the run read as
//! working for good (Luke, 12/29).

use std::collections::HashMap;

use serde_json::{Map, Value, json};

#[derive(Default)]
struct Reader {
    id: String,
    parts: Vec<String>,
    ended: bool,
    /// The input of each call, by the call's id.
    calls: HashMap<String, Value>,
    /// What goes on in the background, by its own id, oldest first.
    background: Vec<(String, Value)>,
}

fn text<'a>(v: &'a Value, at: &str) -> &'a str {
    v.pointer(at).and_then(Value::as_str).unwrap_or_default()
}

fn items(rec: &Value) -> impl Iterator<Item = &Value> {
    let content = rec.pointer("/message/content").and_then(Value::as_array);
    content.into_iter().flatten()
}

impl Reader {
    fn line(&mut self, rec: &Value) {
        let is = |key: &str| rec.get(key).and_then(Value::as_bool) == Some(true);
        if is("isSidechain") {
            return;
        }
        match text(rec, "/type") {
            "assistant" => self.reply(rec, is("isApiErrorMessage")),
            "user" => {
                self.went_on(rec);
                // Claude's own remarks, such as what a hook said, begin no turn.
                self.ended &= is("isMeta");
            }
            "queue-operation" => self.background_ended(text(rec, "/content")),
            _ => {}
        }
    }

    fn reply(&mut self, rec: &Value, error: bool) {
        let id = text(rec, "/message/id");
        if id != self.id {
            id.clone_into(&mut self.id);
            self.parts.clear();
        }
        for item in items(rec) {
            match text(item, "/type") {
                "text" if !text(item, "/text").trim().is_empty() => {
                    self.parts.push(text(item, "/text").trim().to_owned());
                }
                "tool_use" => {
                    let input = item.get("input").cloned().unwrap_or_default();
                    // It stopped a background command itself.
                    for key in ["/task_id", "/shell_id"] {
                        let stopped = text(&input, key);
                        self.background.retain(|(id, _)| id != stopped);
                    }
                    self.calls.insert(text(item, "/id").to_owned(), input);
                }
                _ => {}
            }
        }
        let stop = text(rec, "/message/stop_reason");
        self.ended = !error
            && text(rec, "/message/model") != "<synthetic>"
            && !stop.is_empty()
            && stop != "tool_use";
    }

    /// A call that returned while its command or its agent works on.
    fn went_on(&mut self, rec: &Value) {
        let result = |key: &str| text(rec, &format!("/toolUseResult/{key}"));
        let (shell, agent) = (result("backgroundTaskId"), result("agentId"));
        let id = if !shell.is_empty() {
            shell
        } else if result("status") == "async_launched" && !agent.is_empty() {
            agent
        } else {
            return;
        };
        let call = items(rec).find_map(|i| self.calls.get(text(i, "/tool_use_id")));
        let mut task = Map::from_iter([("id".to_owned(), json!(id))]);
        for key in ["command", "description"] {
            if let Some(v) = call.and_then(|c| c.get(key)) {
                task.insert(key.to_owned(), v.clone());
            }
        }
        self.background.push((id.to_owned(), Value::Object(task)));
    }

    fn background_ended(&mut self, notice: &str) {
        let id = notice
            .trim_start()
            .strip_prefix("<task-notification>")
            .and_then(|n| n.split_once("<task-id>")?.1.split_once("</task-id>"));
        if let Some((id, _)) = id {
            self.background.retain(|(b, _)| b != id.trim());
        }
    }
}

/// What `Stop` would have said, if the last thing in `log` is the end of a turn. One that failed or
/// that the person stopped is not.
pub(super) fn stop_payload(log: &str) -> Option<Value> {
    let mut r = Reader::default();
    for line in log.lines() {
        if let Ok(rec) = serde_json::from_str::<Value>(line) {
            r.line(&rec);
        }
    }
    let tasks: Vec<Value> = r.background.into_iter().map(|(_, t)| t).collect();
    r.ended.then(|| {
        json!({
            "last_assistant_message": r.parts.join("\n\n"),
            "background_tasks": tasks,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(id: &str, stop: Option<&str>, item: &Value) -> Value {
        json!({ "type": "assistant", "message": { "id": id, "content": [item], "stop_reason": stop } })
    }
    fn says(id: &str, stop: Option<&str>, text: &str) -> Value {
        reply(id, stop, &json!({ "type": "text", "text": text }))
    }
    fn person(text: &str) -> Value {
        json!({ "type": "user", "message": { "role": "user", "content": text } })
    }
    /// A call whose command goes on as `b1`.
    fn starts(command: &str) -> [Value; 2] {
        let input = json!({ "command": command, "run_in_background": true });
        [
            reply(
                "m1",
                Some("tool_use"),
                &json!({ "type": "tool_use", "id": "c1", "input": input }),
            ),
            json!({
                "type": "user",
                "message": { "content": [{ "type": "tool_result", "tool_use_id": "c1" }] },
                "toolUseResult": { "backgroundTaskId": "b1" },
            }),
        ]
    }
    fn read(lines: &[Value]) -> Option<Value> {
        let lines: Vec<String> = lines.iter().map(Value::to_string).collect();
        stop_payload(&lines.join("\n"))
    }

    #[test]
    fn the_end_of_a_turn_is_its_last_reply() {
        let mut log = vec![
            person("Go"),
            says("m1", None, "Done."),
            says("m1", Some("end_turn"), "Ready to merge."),
            json!({ "type": "attachment" }),
            json!({ "type": "user", "isMeta": true, "message": { "content": "a hook failed" } }),
        ];
        let stop = read(&log).unwrap();
        assert_eq!(stop["last_assistant_message"], "Done.\n\nReady to merge.");
        assert_eq!(stop["background_tasks"], json!([]));
        // The next turn is on.
        log.push(person("And now?"));
        assert_eq!(read(&log), None);
    }

    #[test]
    fn a_turn_that_goes_on_failed_or_was_stopped_did_not_end() {
        let end = Some("end_turn");
        assert_eq!(read(&[]), None);
        assert_eq!(read(&[says("m1", None, "I look")]), None);
        assert_eq!(read(&[says("m1", Some("tool_use"), "I look")]), None);
        let stopped = person("[Request interrupted by user]");
        assert_eq!(read(&[says("m1", None, "I look"), stopped]), None);
        let mut failed = says("m1", end, "API Error: 500");
        failed["isApiErrorMessage"] = json!(true);
        assert_eq!(read(&[failed]), None);
        let mut helper = says("m2", end, "a helper's words");
        helper["isSidechain"] = json!(true);
        assert_eq!(read(&[person("Go"), helper]), None);
    }

    #[test]
    fn what_still_runs_in_the_background_is_told() {
        let mut log = starts("make test").to_vec();
        log.push(says("m2", Some("end_turn"), "The tests run."));
        let on = read(&log).unwrap();
        assert_eq!(on["background_tasks"][0]["command"], "make test");

        let ended = json!({
            "type": "queue-operation",
            "operation": "enqueue",
            "content": "<task-notification>\n<task-id>b1</task-id>\n</task-notification>",
        });
        log.insert(2, ended);
        assert_eq!(read(&log).unwrap()["background_tasks"], json!([]));

        let kill = json!({ "type": "tool_use", "id": "c2", "input": { "task_id": "b1" } });
        log[2] = reply("m3", Some("tool_use"), &kill);
        assert_eq!(read(&log).unwrap()["background_tasks"], json!([]));
    }
}
