//! Client transcripts: a Trunk Recorder Pro plugin that keeps the transcripts apps connected to
//! the recorder make (on a phone, a Mac) with their calls, for recorders that run no transcriber.
//!
//! An app sends one with the `transcript` action (`pluginAction`, so control access only). The
//! plugin looks the call up in the recorder's call store by its path, and files the transcript
//! with it unless the call already has one: the first transcript of a call is the one kept,
//! whoever made it.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use serde::Deserialize;
use trunk_recorder_plugin::{
    Action, CallsPage, CallsQuery, Host, Manifest, NoConfig, Plugin, Product, ProductData, Reply, Segment, Setup, StoredCall, Topic, Transcript,
};

/// How many transcribed calls are remembered, besides the call store: those transcribed since
/// the store last wrote.
const REMEMBERED: usize = 5000;
const LONGEST_TEXT: usize = 4000;
const MOST_SEGMENTS: usize = 500;
/// Lookups waiting for the recorder's answer. The recorder gives up on an action after 15 s.
const MOST_WAITING: usize = 256;
const WAIT_FOR: Duration = Duration::from_secs(20);

/// What an app sends.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Sent {
    /// The call's path under the capture folder, without extension.
    path: String,
    /// The call's transmission id, when the app knows it: checked against the call's.
    #[serde(default)]
    transmission_id: String,
    text: String,
    /// BCP 47 ("en-US"); empty when not known.
    #[serde(default)]
    language: String,
    /// What made it ("apple-speech"): shown with it.
    #[serde(default)]
    model: String,
    #[serde(default)]
    segments: Vec<SentSegment>,
}

/// A piece of the transcript, ms from the start of the call's audio.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SentSegment {
    start_ms: u32,
    end_ms: u32,
    text: String,
    #[serde(default)]
    confidence: Option<f32>,
}

impl Sent {
    fn check(&mut self) -> Result<(), &'static str> {
        self.text = self.text.trim().to_string();
        if self.text.is_empty() {
            return Err("The transcript is empty");
        }
        if self.text.chars().count() > LONGEST_TEXT {
            return Err("The transcript is too long");
        }
        if self.path.is_empty() || self.path.len() > 300 || self.path.starts_with('/') || self.path.contains("..") || self.path.contains('\\') {
            return Err("That isn't a call's path");
        }
        if self.transmission_id.len() > 200 || self.language.len() > 35 || self.model.chars().count() > 60 {
            return Err("The transcript isn't labeled properly");
        }
        if self.segments.len() > MOST_SEGMENTS {
            return Err("The transcript has too many segments");
        }
        let fine = |s: &SentSegment| s.end_ms >= s.start_ms && s.text.chars().count() <= LONGEST_TEXT && s.confidence.is_none_or(|c| (0.0..=1.0).contains(&c));
        if !self.segments.iter().all(fine) {
            return Err("A segment isn't right");
        }
        Ok(())
    }

    /// The transcript, of `call`.
    fn product(self, call: &StoredCall) -> Product {
        let segments = self
            .segments
            .into_iter()
            .map(|s| Segment { start_ms: s.start_ms, end_ms: s.end_ms, text: s.text, confidence: s.confidence, ..Segment::default() })
            .collect();
        let words = Transcript { text: self.text, language: self.language, model: self.model, segments };
        Product::of_call(&call.path, &call.record, words)
    }
}

fn is_transcript(p: &Product) -> bool {
    matches!(p.data, ProductData::Transcript(_))
}

/// The calls that have a transcript, by transmission id: the newest [`REMEMBERED`].
#[derive(Default)]
struct Transcribed {
    ids: HashSet<String>,
    order: VecDeque<String>,
}

impl Transcribed {
    fn has(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    /// False when `id` was already there.
    fn add(&mut self, id: &str) -> bool {
        if !self.ids.insert(id.to_string()) {
            return false;
        }
        self.order.push_back(id.to_string());
        if self.order.len() > REMEMBERED
            && let Some(old) = self.order.pop_front()
        {
            self.ids.remove(&old);
        }
        true
    }
}

/// A transcript waiting for its call to be looked up.
struct Waiting {
    sent: Sent,
    reply: Reply,
    since: Instant,
}

struct ClientTranscripts {
    host: Host,
    transcribed: Transcribed,
    waiting: HashMap<u64, Waiting>,
}

impl ClientTranscripts {
    /// Files `sent` with the call the store answered with, or says why not.
    fn file(&mut self, w: Waiting, page: CallsPage) {
        let Some(call) = page.entries.into_iter().find(|c| c.path == w.sent.path) else {
            return w.reply.fail("The recorder has no call at that path");
        };
        let id = call.record.transmission_id.clone();
        if id.is_empty() {
            return w.reply.fail("That call can't be named");
        }
        if !w.sent.transmission_id.is_empty() && w.sent.transmission_id != id {
            return w.reply.fail("That path is another call's");
        }
        if call.record.encrypted {
            return w.reply.fail("That call is encrypted");
        }
        if call.products.iter().any(is_transcript) || !self.transcribed.add(&id) {
            return w.reply.ok("The call already has a transcript");
        }
        self.host.product(w.sent.product(&call));
        w.reply.ok("Kept with the call");
    }
}

impl Plugin for ClientTranscripts {
    type Config = NoConfig;
    type SystemConfig = NoConfig;

    fn manifest() -> Manifest {
        Manifest { name: "Client transcripts".into(), subscribe: vec![Topic::Product(Some(Transcript::KIND.into()))], ..trunk_recorder_plugin::manifest!() }
    }

    fn start(host: Host, _setup: Setup<NoConfig, NoConfig>) -> Result<Self, String> {
        Ok(Self { host, transcribed: Transcribed::default(), waiting: HashMap::new() })
    }

    /// A transcript, ours or another plugin's: that call needs no other.
    fn product(&mut self, product: Product) {
        if !product.transmission_id.is_empty() {
            self.transcribed.add(&product.transmission_id);
        }
    }

    fn action(&mut self, a: Action, reply: Reply) {
        if a.action != "transcript" {
            return reply.fail("This plugin has no such action");
        }
        let mut sent: Sent = match serde_json::from_value(a.value) {
            Ok(s) => s,
            Err(e) => return reply.fail(format!("Not a transcript: {e}")),
        };
        if let Err(e) = sent.check() {
            return reply.fail(e);
        }
        if !sent.transmission_id.is_empty() && self.transcribed.has(&sent.transmission_id) {
            return reply.ok("The call already has a transcript");
        }
        // Lookups the recorder never answered (it stopped asking after 15 s): their replies fail.
        self.waiting.retain(|_, w| w.since.elapsed() < WAIT_FOR);
        if self.waiting.len() >= MOST_WAITING {
            return reply.fail("Too many transcripts at once: try again shortly");
        }
        let request = self.host.calls(CallsQuery { path: Some(sent.path.clone()), limit: Some(1), ..CallsQuery::default() });
        self.waiting.insert(request, Waiting { sent, reply, since: Instant::now() });
    }

    fn calls(&mut self, request: u64, page: CallsPage) {
        if let Some(w) = self.waiting.remove(&request) {
            self.file(w, page);
        }
    }
}

fn main() {
    trunk_recorder_plugin::run::<ClientTranscripts>();
}

#[cfg(test)]
mod tests;
