# The agent hooks' own tests (#87); the workflow's path filter runs them only when the hooks change.
section "shared-tree guard"
python3 .claude/hooks/test-guard-shared-tree.py
section "session start"
python3 .claude/hooks/test-session-start.py
section "format after edit"
python3 .claude/hooks/test-format-rust.py
