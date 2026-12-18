# Client transcripts for Trunk Recorder Pro

Keeps the transcripts that apps connected to [Trunk Recorder Pro](https://github.com/TrunkRecorder/trunk-recorder-pro)
make, on a phone or a Mac, with their calls. Everyone watching the recorder then sees the same text, and your other
plugins get it, as they would a transcriber plugin's.

It's for recorders that run no transcriber of their own. Where one runs (the
[Transcribe](https://github.com/TrunkRecorder/trunk-plugin-transcribe) or
[Whisper](https://github.com/connorjfarrell/trunk-plugin-whisper) plugin), it changes nothing: **the first transcript of
a call is the one kept**, whoever made it, so a call is never transcribed twice.

The plugin sends nothing anywhere and transcribes nothing itself. It has no settings.

## What it needs

- **Trunk Recorder Pro v0.7.0 or newer.**
- **An app that sends transcripts.** TRP Companion for iPhone and iPad does, from Listen ›
  Calls › **Share mine with the recorder** (off until you turn it on).
- **Control access** for that app: only someone signed in as an Admin can send transcripts.

## Setting it up

In **Setup → Plugins**, install **Client transcripts** from the store and turn it on. Apps that send transcripts see
that it's running and offer their switch.

## For app developers: sending a transcript

Send the recorder a `pluginAction` (see its [API](https://github.com/TrunkRecorder/trunk-recorder-pro/blob/main/docs/api/README.md)),
with your connection's control access:

```json
{
  "type": "pluginAction",
  "id": 17,
  "plugin": "client-transcripts",
  "action": "transcript",
  "value": {
    "path": "camco/2026/12/14/101-1765700000_851012500",
    "transmissionId": "camco-1765700000-101",
    "text": "Engine 4 responding",
    "language": "en-US",
    "model": "apple-speech",
    "segments": [{ "startMs": 0, "endMs": 1200, "text": "Engine 4 responding", "confidence": 0.9 }]
  }
}
```

| Field | | |
|---|---|---|
| `path` | required | The call's path under the capture folder, without extension: as the recorder gives it in its call lists. |
| `text` | required | The whole transcript, at most 4,000 characters. |
| `transmissionId` | optional | The call's transmission id. When given, it must be that call's. |
| `language` | optional | BCP 47, such as `en-US`. |
| `model` | optional | What made it, such as `apple-speech`. Shown with the transcript, so people know where it came from. |
| `segments` | optional | Up to 500 pieces, each with `startMs` and `endMs` from the start of the call's audio, its `text`, and a `confidence` from 0 to 1 if you have one. |

The recorder answers with a `pluginActionResult` for the same `id`:

| `ok` | `message` | |
|---|---|---|
| `true` | `Kept with the call` | Filed. Every client watching gets it as a `product` of kind `transcript`, `by` `client-transcripts`. |
| `true` | `The call already has a transcript` | Another transcriber, or another app, got there first. Nothing changed. |
| `false` | why not | The call isn't in the recorder's call store, the `transmissionId` is another call's, the call is encrypted, or what was sent isn't a transcript. |

Before you transcribe a call, look at its `products`: if it already has a transcript, use that.

## Building

```sh
cargo build --release
cargo test
```

Then add `target/release/client-transcripts` in **Setup → Plugins**. To try it on calls already recorded:
`trunk-pro plugin run ./target/release/client-transcripts ~/TrunkRecorderPro --limit 5`.

## License

MIT
