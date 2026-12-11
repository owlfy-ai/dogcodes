//! Plays one process recording back to a driver.
//!
//! The recording is a partial order: an output may be sent once every input
//! recorded before it has arrived. Inputs may arrive in any order and are
//! matched by protocol shape (`Line::key`), never by payload, so drivers can
//! vary prompts, paths and request ids between runs.

use serde_json::Value;

use crate::tape::{Event, Line};

#[derive(Debug, PartialEq)]
pub enum Output {
    Stdout(String),
    Stderr(String),
    Exit(Option<i32>),
}

#[derive(Debug, PartialEq)]
pub struct Mismatch {
    pub received: String,
    pub expected: Vec<String>,
}

pub struct Replayer {
    events: Vec<Event>,
    consumed: Vec<bool>,
    cursor: usize,
    /// Recorded driver request id → id the driver sent this time.
    ids: Vec<(Value, Value)>,
}

impl Replayer {
    #[must_use]
    pub fn new(events: Vec<Event>) -> Self {
        let consumed = vec![false; events.len()];
        Self {
            events,
            consumed,
            cursor: 0,
            ids: Vec::new(),
        }
    }

    /// Outputs whose recorded inputs have all arrived, in recorded order.
    pub fn ready(&mut self) -> Vec<Output> {
        let mut outputs = Vec::new();
        while let Some(event) = self.events.get(self.cursor) {
            match event {
                Event::In(_) if !self.consumed[self.cursor] => break,
                Event::Start { .. } | Event::In(_) => {}
                Event::Out(line) => {
                    let mut line = line.clone();
                    line.rewrite_response_id(&self.ids);
                    outputs.push(Output::Stdout(line.render()));
                }
                Event::Err { text } => outputs.push(Output::Stderr(text.clone())),
                Event::Exit { code } => {
                    outputs.push(Output::Exit(*code));
                    self.cursor = self.events.len();
                    return outputs;
                }
            }
            self.cursor += 1;
        }
        outputs
    }

    /// Matches one driver input against the earliest unconsumed recording of
    /// the same shape.
    pub fn accept(&mut self, raw: &str) -> Result<(), Mismatch> {
        let received = Line::parse(raw);
        let key = received.key();
        let index = self
            .events
            .iter()
            .enumerate()
            .position(|(index, event)| {
                !self.consumed[index] && matches!(event, Event::In(line) if line.key() == key)
            })
            .ok_or_else(|| Mismatch {
                received: raw.to_owned(),
                expected: self.expected(),
            })?;
        self.consumed[index] = true;
        if let Event::In(recorded) = &self.events[index]
            && let (Some(recorded), Some(actual)) = (recorded.request_id(), received.request_id())
            && recorded != actual
        {
            self.ids.retain(|(known, _)| known != recorded);
            self.ids.push((recorded.clone(), actual.clone()));
        }
        Ok(())
    }

    /// Shapes of the inputs the recording still waits for.
    #[must_use]
    pub fn expected(&self) -> Vec<String> {
        self.events
            .iter()
            .enumerate()
            .filter_map(|(index, event)| match event {
                Event::In(line) if !self.consumed[index] => Some(line.key()),
                _ => None,
            })
            .collect()
    }

    #[must_use]
    pub fn finished(&self) -> bool {
        self.cursor >= self.events.len()
    }

    /// Exit status when the driver closes stdin: the recorded one if the
    /// recording ends in an exit, otherwise a clean exit like an agent on EOF.
    #[must_use]
    pub fn exit_on_eof(&self) -> i32 {
        self.events
            .iter()
            .find_map(|event| match event {
                Event::Exit { code } => Some(code.unwrap_or(0)),
                _ => None,
            })
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input(value: Value) -> Event {
        Event::In(Line::parse(&value.to_string()))
    }
    fn output(value: Value) -> Event {
        Event::Out(Line::parse(&value.to_string()))
    }
    fn stdout(value: Value) -> Output {
        Output::Stdout(value.to_string())
    }

    #[test]
    fn responses_follow_the_ids_the_driver_actually_sent() {
        let mut replay = Replayer::new(vec![
            input(json!({"id":0,"method":"initialize"})),
            output(json!({"id":0,"result":{"ok":true}})),
            output(json!({"id":0,"method":"approve"})),
            input(json!({"id":0,"result":{"decision":"decline"}})),
            output(json!({"method":"done"})),
        ]);
        assert!(replay.ready().is_empty());
        replay.accept(r#"{"id":41,"method":"initialize"}"#).unwrap();
        // The agent's own request id 0 is not a response and stays unchanged.
        assert_eq!(
            replay.ready(),
            [
                stdout(json!({"id":41,"result":{"ok":true}})),
                stdout(json!({"id":0,"method":"approve"}))
            ]
        );
        replay
            .accept(r#"{"id":0,"result":{"decision":"decline"}}"#)
            .unwrap();
        assert_eq!(replay.ready(), [stdout(json!({"method":"done"}))]);
        assert!(replay.finished());
    }

    #[test]
    fn inputs_may_arrive_out_of_recorded_order() {
        let mut replay = Replayer::new(vec![
            input(json!({"id":1,"method":"a"})),
            input(json!({"method":"b"})),
            output(json!({"id":1,"result":{}})),
            Event::Exit { code: Some(3) },
        ]);
        replay.accept(r#"{"method":"b"}"#).unwrap();
        assert!(replay.ready().is_empty());
        replay.accept(r#"{"id":9,"method":"a"}"#).unwrap();
        assert_eq!(
            replay.ready(),
            [stdout(json!({"id":9,"result":{}})), Output::Exit(Some(3))]
        );
    }

    #[test]
    fn unrecorded_inputs_are_reported_with_what_was_expected() {
        let mut replay = Replayer::new(vec![input(json!({"id":1,"method":"session/new"}))]);
        let mismatch = replay
            .accept(r#"{"id":1,"method":"session/load"}"#)
            .unwrap_err();
        assert_eq!(mismatch.expected, ["call:session/new"]);
    }
}
