+++
id = "agent-files-in-crate"
topic = "why the crate ships the agent rule, skills, and marketplace file"
confidence = "high"
assessed = "2026-12-29"
judged = "685b6ab666e97dee"
recheck = "cargo package --list | grep -E '^(agent|\\.claude-plugin)/'"

[[stem]]
provenance = "command"
run = "cargo package --list --allow-dirty | grep -E '^(agent|\\.claude-plugin)/'"
output = '''
.claude-plugin/marketplace.json
agent/.claude-plugin/plugin.json
agent/rule.md
agent/skills/epistem/SKILL.md
agent/skills/epistem-cleanup/SKILL.md
agent/skills/epistem-to-global/SKILL.md
agent/skills/epistem-to-repo/SKILL.md
agent/skills/epistemizer/SKILL.md
'''
observed = "2026-12-29"
expires = "2027-01-28"

[[stem]]
provenance = "source"
path = "Cargo.toml"
quote = '''
# This repository's own store, agent instructions, and development config. The rule and
# skills for users' agents, in agent/, ship (epistem/agent-files-in-crate.md).
exclude = [
    "/epistem/",
    "/AGENTS.md",
    "/.github/",
    "/.pre-commit-config.yaml",
    "/.pre-commit-hooks.yaml",
    "/checkmake.ini",
    "/deny.toml",
    "/Makefile",
]
'''
+++

The crate ships agent/ and .claude-plugin/marketplace.json: the exclude list in
Cargo.toml leaves them in. They are documentation for users of the tool, as
documentation/ is, and each release's crate then holds the rule and skills that describe
that release's commands, for readers who install from crates.io and do not clone the
repository.

High: the package list printed on the day recorded includes the eight files.
