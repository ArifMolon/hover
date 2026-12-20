# 03: Honcho takes preferences and can forget a conclusion

**What to build:** A stated preference ("Bana kısa cevap ver.", "Bundan sonra commit mesajlarını İngilizce yaz.") is saved to Honcho as a conclusion; a conclusion can be deleted by id. Recall errors are returned to the seam instead of swallowed.

**Blocked by:** 02

**Owner:** agent

**Status:** ready-for-agent

Spec stories: 7, 8. Decision quote (AMB row 6): "Honcho write as a preference for all projects; with \"bu projede\" the router treats it as a project convention (OKF, refuse and say where)."

- [ ] Honcho source is ReadWrite. Save posts `{"conclusions":[{"content","observer_id","observed_id"}]}` to `/v3/workspaces/{w}/conclusions`, observer and observed = configured peer (body verified against Honcho 3.6.2 openapi.json).
- [ ] Forget sends `DELETE /v3/workspaces/{w}/conclusions/{id}`; 404 → `false`.
- [ ] Recall returns `Err` on failure; plain recall through the seam still yields no hits (existing behaviour).
- [ ] Fake server gains a status code (`serve_status`); tests `save_posts_for_the_peer`, `forget_deletes_by_id`, `failed_write_is_an_error`; the old "writes are refused" test changes accordingly.
- [ ] Only touches the Honcho source file (and its tests).
- [ ] (from R02 review L1) A save that times out after 2 s but lands in Honcho must not leave two copies silently: after a timeout, check once (query for the same content) before the local fallback, or say both copies exist; test with a slow fake.
