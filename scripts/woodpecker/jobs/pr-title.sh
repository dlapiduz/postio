# The PR title against the commit rules: PRs merge squashed, so the title is main's subject, and a
# title edited on GitHub bypasses the commit-msg hook. Read from the environment, never interpolated:
# a title is attacker-controlled text.
python3 scripts/commit-msg.py --title "${CI_COMMIT_MESSAGE:?Woodpecker sets the PR title here}"
