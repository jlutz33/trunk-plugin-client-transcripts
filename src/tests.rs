use serde_json::{Value, json};
use trunk_recorder_plugin::{CallRecord, HostMessage, PluginMessage, testing};

use super::*;

const PATH: &str = "sys1/2026/12/14/101-1765700000_851012500";

fn sent(path: &str, text: &str) -> Sent {
    Sent { path: path.into(), transmission_id: String::new(), text: text.into(), language: "en-US".into(), model: String::new(), segments: Vec::new() }
}

fn stored(path: &str, id: &str, products: Vec<Product>) -> StoredCall {
    StoredCall {
        path: path.into(),
        record: CallRecord { transmission_id: id.into(), talkgroup: 101, ..CallRecord::default() },
        audio: true,
        json: true,
        products,
    }
}

fn action(request: u64, value: Value) -> HostMessage {
    HostMessage::Action(Action { request, action: "transcript".into(), value })
}

fn answer(request: u64, entries: Vec<StoredCall>) -> HostMessage {
    HostMessage::Calls { request, page: CallsPage { entries, ..CallsPage::default() } }
}

/// (request, ok, message) of each action answer.
type Answers = Vec<(u64, bool, String)>;

/// Runs the plugin on `messages` after a hello: its action answers (request, ok, message), what
/// it filed, and the paths it looked up.
fn run(messages: Vec<HostMessage>) -> (Answers, Vec<Product>, Vec<String>) {
    let dir = testing::temp_dir("client-transcripts");
    let mut all = vec![HostMessage::Hello(testing::hello(&dir, json!({})))];
    all.extend(messages);
    let out = testing::run::<ClientTranscripts>(all);
    let mut answers = Vec::new();
    let mut asked = Vec::new();
    for m in &out.messages {
        match m {
            PluginMessage::ActionResult { request, ok, message } => answers.push((*request, *ok, message.clone())),
            PluginMessage::CallsQuery { query, .. } => asked.push(query.path.clone().unwrap_or_default()),
            _ => {}
        }
    }
    (answers, out.products(), asked)
}

#[test]
fn checks_what_it_is_sent() {
    assert!(sent(PATH, " engine four ").check().is_ok());
    assert!(sent(PATH, "   ").check().is_err());
    assert!(sent("../etc/x", "words").check().is_err());
    assert!(sent("/abs", "words").check().is_err());
    assert!(sent(PATH, &"a".repeat(LONGEST_TEXT + 1)).check().is_err());
    let mut backwards = sent(PATH, "words");
    backwards.segments.push(SentSegment { start_ms: 900, end_ms: 100, text: "words".into(), confidence: None });
    assert!(backwards.check().is_err());
    let mut sure = sent(PATH, "words");
    sure.segments.push(SentSegment { start_ms: 0, end_ms: 100, text: "words".into(), confidence: Some(1.5) });
    assert!(sure.check().is_err());
}

#[test]
fn files_it_with_the_call_the_store_has() {
    let value = json!({"path": PATH, "text": "Engine 4 responding", "language": "en-US", "model": "apple-speech",
        "segments": [{"startMs": 0, "endMs": 1200, "text": "Engine 4 responding", "confidence": 0.9}]});
    let (answers, filed, asked) = run(vec![action(7, value), answer(1, vec![stored(PATH, "sys1-1765700000-101", vec![])])]);
    assert_eq!(asked, [PATH]);
    assert_eq!(answers, [(7, true, "Kept with the call".to_string())]);
    let p = &filed[0];
    assert_eq!((p.transmission_id.as_str(), p.call.as_ref().unwrap().path.as_str()), ("sys1-1765700000-101", PATH));
    let ProductData::Transcript(t) = &p.data else { panic!("a transcript") };
    assert_eq!((t.text.as_str(), t.model.as_str(), t.language.as_str(), t.segments.len()), ("Engine 4 responding", "apple-speech", "en-US", 1));
    assert_eq!((t.segments[0].end_ms, t.segments[0].confidence), (1200, Some(0.9)));
}

#[test]
fn keeps_the_first_only() {
    let whisper = Product::of("sys1-1", Transcript { text: "from whisper".into(), ..Transcript::default() });
    let value = json!({"path": PATH, "text": "mine"});
    // The store already has one.
    let (answers, filed, _) = run(vec![action(1, value.clone()), answer(1, vec![stored(PATH, "sys1-1", vec![whisper.clone()])])]);
    assert_eq!((answers[0].1, answers[0].2.as_str(), filed.len()), (true, "The call already has a transcript", 0));
    // One came while the store hadn't written it yet.
    let (answers, filed, _) = run(vec![HostMessage::Product(whisper), action(1, value.clone()), answer(1, vec![stored(PATH, "sys1-1", vec![])])]);
    assert_eq!((answers[0].2.as_str(), filed.len()), ("The call already has a transcript", 0));
    // Two apps at once: the second is turned away though the store had none for either.
    let (answers, filed, _) =
        run(vec![action(1, value.clone()), action(2, value), answer(1, vec![stored(PATH, "sys1-1", vec![])]), answer(2, vec![stored(PATH, "sys1-1", vec![])])]);
    assert_eq!(answers.iter().map(|a| a.2.as_str()).collect::<Vec<_>>(), ["Kept with the call", "The call already has a transcript"]);
    assert_eq!(filed.len(), 1);
}

#[test]
fn turns_away_calls_it_cant_find_or_shouldnt_have() {
    let (answers, filed, _) = run(vec![action(1, json!({"path": PATH, "text": "words"})), answer(1, vec![])]);
    assert_eq!((answers[0].1, answers[0].2.as_str(), filed.len()), (false, "The recorder has no call at that path", 0));
    let (answers, _, _) =
        run(vec![action(1, json!({"path": PATH, "transmissionId": "other", "text": "words"})), answer(1, vec![stored(PATH, "sys1-1", vec![])])]);
    assert_eq!((answers[0].1, answers[0].2.as_str()), (false, "That path is another call's"));
    let mut secret = stored(PATH, "sys1-1", vec![]);
    secret.record.encrypted = true;
    let (answers, _, _) = run(vec![action(1, json!({"path": PATH, "text": "words"})), answer(1, vec![secret])]);
    assert_eq!((answers[0].1, answers[0].2.as_str()), (false, "That call is encrypted"));
}

#[test]
fn answers_what_it_cant_take_without_asking() {
    let (answers, _, asked) = run(vec![action(1, json!({"path": PATH})), HostMessage::Action(Action { request: 2, action: "other".into(), value: json!({}) })]);
    assert!(asked.is_empty());
    assert!(answers.iter().all(|a| !a.1), "{answers:?}");
    assert!(answers[0].2.starts_with("Not a transcript"), "{answers:?}");
}

#[test]
fn a_lookup_never_answered_fails_its_reply() {
    // Input ends before the recorder answers: the reply is dropped, and says so.
    let (answers, filed, _) = run(vec![action(1, json!({"path": PATH, "text": "words"}))]);
    assert_eq!((answers[0].1, filed.len()), (false, 0));
}

#[test]
fn remembers_the_newest_transcribed_calls() {
    let mut t = Transcribed::default();
    assert!(t.add("a"));
    assert!(!t.add("a"));
    for i in 0..REMEMBERED {
        t.add(&i.to_string());
    }
    assert!(!t.has("a") && t.add("a"), "forgotten once it's old");
}
