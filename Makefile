# Root entry points. Rust: one Cargo workspace.
.PHONY: lint test test-web budget check help agent-bundle

help:
	@echo "make lint     cargo fmt --check + clippy"
	@echo "make test     cargo test (SQLite; add LOAMZ_TEST_POSTGRES_URL and --include-ignored for Postgres)"
	@echo "make budget   release build: idle memory, start time, one binary"
	@echo "make test-web  web app: types and unit tests"
	@echo "make check    lint + test"
	@echo "make quick    check + the PostgreSQL tests, with a report (about 2 minutes warm)"
	@echo "make full     quick + the end-to-end smoke on debug binaries, with a report (about 4 minutes)"
	@echo "make hooks    install the git hooks (.githooks): secrets and format on commit, lint and web on push"
	@echo "make test-clean  remove the databases the tests left behind"
	@echo "make agent-bundle  build the compute agent bundle for customer machines"

lint:
	cargo fmt --check
	cargo clippy --workspace --all-targets -- -D warnings

test:
	cargo test --workspace

test-web:
	cd web && pnpm exec tsc --noEmit && pnpm test

budget:
	scripts/budget.sh

check: lint test test-web

quick:
	scripts/full-check.sh --quick

full:
	scripts/full-check.sh

hooks:
	git config core.hooksPath .githooks
	@echo "hooks installed: pre-commit (secrets, size, format, syntax), commit-msg (plain message), pre-push (lint, web)"

test-clean:
	scripts/test-clean.sh

# Customer machine agent bundle: self-contained installer holding the runner, runsc, the rootfs and the Nanook helper's Python.
agent-bundle:
	scripts/package-agent.sh
