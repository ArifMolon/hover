# 02: Writes go to their owner, with fallback to the local store

**What to build:** A write request is saved to the router's owner through a new `save_to`; when that owner is off, read-only, errors or passes the 2 s limit, the fact is saved to the local store and the reply says so in the request's language ("Honcho'ya ulaşamadım, bu cihaza kaydettim" / "Honcho was unreachable, so I kept it on this device"). Proven against fake sources.

**Blocked by:** 01

**Owner:** agent

**Status:** ready-for-agent

Spec stories: 16, 17, 22. Decision quote (grill q4): "Yazmayı local store'a yap ve 'Honcho kapalıydı, buraya kaydettim' de; silmede yapılanı ve yapılamayanı ayrı söyle".

- [ ] Seam: `Access::Append` (creates, never forgets; hits stay `read_only`), `Sources::save_to(name)`, `Sources::search_each` (per-source result, guarded hits masked with the redactor, not dropped). `MemorySource` trait unchanged; contract test passes.
- [ ] Actor write path with fallback and a TR/EN message; result carries `route.fallback`.
- [ ] Voice `save_memory` goes through the actor and gains optional `kind` (preference, note, fact); catalogue golden updated.
- [ ] "Remember this for later." saves the last result locally and says what was saved; no previous result → asks (row 35).
- [ ] Workflow saves keep working as today (rows 44, 45, 50).
- [ ] Tests: fake outside source down → local save + message TR and EN; fake ReadOnly owner → local + message.
