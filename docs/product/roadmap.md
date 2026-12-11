# Roadmap

Pillars, and the goals under each. ✅ done · 🛠️ in progress · 📅 planned for that stage · ❓ maybe. Small tasks live in `tasks/` and the
[proposals](../proposals/); features in [requirements](requirements.md); how they are built in [design](../design/).

**Beta:** the owner and fewer than three invited customers use it for real work, on their own bucket and machines. We run governance
only; billing is by hand.

| Pillar | Goal | Built | Beta | After |
|---|---|:-:|:-:|:-:|
| **Identity** | Sign in with Keycloak, organizations, groups | ✅ | | |
| | Service principals and access tokens | ✅ | | |
| | Enforced MFA and federation | | 📅 | |
| | SCIM sync, enterprise SSO | | | ❓ |
| **Governance and security** | Grants, ownership, 404 for what you cannot see | ✅ | | |
| | Audit chain, every refusal recorded | ✅ | | |
| | Row filters, column masks, erase | ✅ | | |
| | Abuse limits and suspending an organization | ✅ | | |
| | Grants on storage and compute | | 📅 | |
| | Hostile security review and beta gates | | 🛠️ | |
| | Lineage, personal-data tools, compliance | | | ❓ |
| **Data** | Catalogs, Iceberg tables, volumes, search | ✅ | | |
| | Bring data in: files, volumes, https | ✅ | | |
| | Compaction and snapshot expiry | ✅ | | |
| | Import from S3, data quality checks | | 📅 | |
| | Materialized views, sharing across organizations | | | ❓ |
| **Compute** | SQL on machines, fast (Polars Nanook being added) | ✅ | | |
| | Jobs, schedules, ingest, alerts | ✅ | | |
| | Functions as agent tools | ✅ | | |
| | Multi-step workflows | ✅ | | |
| | Agent sandboxes, streamed results | | 🛠️ | |
| | Triggers on table change, more providers | | | ❓ |
| **Storage** | The customer's own bucket, credentials in OpenBao | ✅ | | |
| | Scoped short-lived access to one folder | ✅ | | |
| | Storage grants, behavior when access is revoked | | 📅 | |
| | External objects | | | ❓ |
| **AI** | MLflow: experiments, models, prompts, files | ✅ | | |
| | Traces (client and OpenTelemetry), evaluation | ✅ | | |
| | Loamz Agents connected (traces, prompts, evaluations) | | 🛠️ | |
| | Evaluation datasets | | 📅 | |
| | Outside judges, function and prompt marketplace | | | ❓ |
| **Console and tools** | Web console, CLI, Python SDK, BI connection | ✅ | | |
| | Docs site | ✅ | | |
| | Console redone around five real user journeys | | 🛠️ | |
| | More client libraries, Terraform provider | | | ❓ |
| **Operations** | Backups, restore check, metrics, limits | ✅ | | |
| | Deploy roles for every service, MLflow included | ✅ | | |
| | One real deployment, restore proven in production | | 📅 | |
| | Safe upgrades, status page | | | ❓ |
| | Hosted Loamz Cloud with billing | | | ❓ |

**Order:** console by user journeys, prove what is built, connect Loamz Agents and build workflows, one real deploy and a rehearsal,
then invite customers. **Needs the owner:** a real server and DNS, the Keycloak realm, the AWS account, the first customers' storage
providers, mail.
