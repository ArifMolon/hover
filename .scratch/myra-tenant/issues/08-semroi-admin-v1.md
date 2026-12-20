# 08 Semroi admin v1: per-tenant settings endpoint
Status: needs-info (grill-auth a3: host, repo, domain)
Blocked by: 01
Spec stories: 6, 9, 10

## What
GET /v1/tenants/<tenant>/settings with a bearer tenant token; answers the settings document from a file in its repo; 401 on a wrong token; no UI. Deployed where a3 says. Myra Agent's pack admin URL points to it.
