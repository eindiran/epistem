+++
id = "master-requires-ci"
topic = "the ruleset on master that requires the CI check"
confidence = "high"
recheck = "Run the run line of each command stem. To test a push, push a commit that has no passing check to master in a scratch fork with the same ruleset."

[[stem]]
provenance = "command"
run = "gh api repos/eindiran/epistem/rules/branches/master --jq '.[] | \"\\(.type) \\(.parameters.required_status_checks[0].context) app=\\(.parameters.required_status_checks[0].integration_id)\"'"
output = '''
required_status_checks check app=15368
'''
observed = "2026-12-06"
expires = "2027-01-05"

[[stem]]
provenance = "command"
run = "gh api repos/eindiran/epistem/rulesets/28907940 --jq '\"\\(.name): \\(.enforcement), bypass \\(.current_user_can_bypass), \\(.bypass_actors | length) bypass actors\"'"
output = '''
master requires CI: active, bypass never, 0 bypass actors
'''
observed = "2026-12-06"
expires = "2027-01-05"

[[stem]]
provenance = "post"
url = "https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/available-rules-for-rulesets"
quote = "Required status checks ensure that all required CI tests are passing before collaborators can make changes to a branch or tag targeted by your ruleset."
observed = "2026-12-06"
expires = "2027-01-05"

[[stem]]
provenance = "message"
who = "the repository's owner"
where = "question in the session that added the CI workflow, 2026-12-06, followed by the order to create the ruleset"
quote = "is it possible to set a ruleset on master preventing PR merges (without checkbox override) until this workflow passes on a pr?"
observed = "2026-12-06"
expires = "2027-01-05"

[[stem]]
provenance = "source"
path = ".github/workflows/ci.yml"
quote = '''
jobs:
  # The ruleset on master requires this job by name
  # (epistem/master-requires-ci.md).
  check:
'''
+++

A ruleset on the default branch of eindiran/epistem, named 'master requires CI',
requires the status check 'check' from GitHub Actions, which is the job of that name in
.github/workflows/ci.yml. Its bypass list is empty, so nobody can merge a pull request
into master before the check has passed on it, the owner included. The owner asked for
it on 2026-12-06. Renaming the job leaves pull requests waiting for a check that never
reports, until the ruleset names the new job. GitHub's documentation says the rule
covers every change to the branch, so a direct push of a commit without a passing check
should be refused as well.

High for the ruleset and its bypass setting, read back from the API after it was
created. That a direct push is refused comes from the documentation and was not tried.
