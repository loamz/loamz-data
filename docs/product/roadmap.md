# Roadmap

Eight pillars. Each row says what it is for, what works today, what the beta still needs, and what comes after. Small tasks live in
`tasks/` and the [proposals](../proposals/); features in [requirements](requirements.md); how they are built in [design](../design/).

**Beta:** the owner and fewer than three invited customers use it for real work, on their own bucket and machines. We run governance
only; billing is by hand.

| Pillar | What it is for | Today | To the beta | After the beta |
|---|---|---|---|---|
| **Identity** | who is asking | sign-in with Keycloak, organizations, groups, service principals, access tokens | enforced MFA and federation | SCIM sync, enterprise SSO |
| **Governance and security** | who may do what, and proof of it | Unity Catalog-style grants, 404 for what you cannot see, audit chain, row filters and masks, erase, abuse limits | grants on storage and compute; hostile security review and beta gates | lineage, personal-data tools, compliance |
| **Data** | tables, files, and getting data in | catalogs, Iceberg tables, volumes, import, compaction, search | import from S3; data quality checks | materialized views, sharing across organizations |
| **Compute** | running things, fast | SQL on machines and serverless, jobs, schedules, ingest, alerts, warm engine, Arrow results | multi-step workflows; agent sandboxes; streamed results | triggers on table change, more providers |
| **Storage** | where the bytes live | the customer's own bucket, per-location credentials in OpenBao, scoped short-lived access | storage grants, behavior when access is revoked | external objects |
| **AI** | ML and GenAI under the same rules | MLflow gateway (experiments, models, prompts, files, traces, evaluation), functions as agent tools | Loamz Agents connected (traces, prompts, evaluations); evaluation datasets | outside judges, a marketplace of functions and prompts |
| **Console and tools** | how people use it | web console, CLI, Python SDK, BI connection, docs site | console redone around five real user journeys | more client libraries, Terraform provider |
| **Operations** | running it for others | backups, restore check, metrics, limits, deploy roles written | one real deployment, restore proven, MLflow and OpenBao in production | safe upgrades, status page, hosted Loamz Cloud with billing |

**Order:** console by user journeys, prove what is built (beta gates, hostile review), connect Loamz Agents and build workflows, one real
deploy and a rehearsal, then invite customers. **Needs the owner:** a real server and DNS, the Keycloak realm, the AWS account, the first
customers' storage providers, mail.
