# Changelog

## [0.1.0]

- Keeps the transcripts apps connected to the recorder send (the `transcript` action, control access) with their
  calls. Each call is looked up in the recorder's call store by its path; a call that already has a transcript, from
  any transcriber, keeps it.
- The app names what made the transcript (`model`), and can send its segments with their times.
