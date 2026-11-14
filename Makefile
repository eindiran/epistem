.DEFAULT_GOAL := help

.PHONY: help
help:
	@printf 'Usage: make <target>\n'
	@printf '\n'
	@printf '  help          Show this help\n'
	@printf '  all           Run check, then build\n'
	@printf '  build         Build all targets\n'
	@printf '  test          Run the test suite (needs git and git-annex)\n'
	@printf '  lint          Run clippy, cargo audit, and shellcheck (read-only)\n'
	@printf '  deny          Check licenses, bans, sources, advisories\n'
	@printf '  store-check   Run epistem check on the store in epistem/\n'
	@printf '  format        Apply cargo fmt in place\n'
	@printf '  format-check  Check formatting without changing files\n'
	@printf '  check         format-check, lint, deny, test, store-check, pre-commit\n'
	@printf '  clean         Remove build artifacts\n'

.PHONY: all
all: check build

.PHONY: build
build:
	cargo build --all-targets --all-features

.PHONY: test
test:
	cargo test --all-features

.PHONY: lint
lint:
	cargo clippy --all-targets --all-features -- -D warnings
	cargo audit
	shellcheck scripts/*.sh

.PHONY: deny
deny:
	cargo deny check

.PHONY: format
format:
	cargo fmt

.PHONY: format-check
format-check:
	cargo fmt --check

.PHONY: store-check
store-check:
	cargo run --quiet -- check

.PHONY: check
check: format-check lint deny test store-check
	pre-commit run --all-files

.PHONY: clean
clean:
	cargo clean
