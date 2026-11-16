+++
id = "claude-code-skill-paths"
topic = "when Claude Code holds back a skill that sets paths"
confidence = "medium"
recheck = "Install the plugin in agent/ and a copy of its skill in .claude/skills/, then ask a session in a repository with a store which epistem skills it has, before and after reading a record."

[[stem]]
provenance = "command"
run = "claude --version"
output = '''
2.1.269 (Claude Code)
'''
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "command"
run = "python3 -I -c 'import sys; d=open(sys.argv[1],\"rb\").read().decode(\"utf-8\",\"replace\"); i=d.find(\"conditionalSkills.set(Pe.name,Pe)\"); print(d[d.rfind(\"for(let Pe of pe)\",0,i):i+34]); k=d.find(\"unconditional, ${\",i); print(d[k:d.find(\"legacy commands\",k)+15]); m=d.find(\"getPluginSkills: Processing ${\"); print(d[m:m+27])' \"$(readlink -f \"$(command -v claude)\")\""
output = '''
for(let Pe of pe){let De=Pe.type==="prompt"&&!!Pe.paths&&Pe.paths.length>0;if(De){let $e=b4e(Pe);if(xe.dynamicSkills.has($e))xe.dynamicSkills.set($e,Pe)}if(De&&!xe.activatedConditionalSkillNames.has(Pe.name))we.push(Pe);else ke.push(Pe)}for(let Pe of we)xe.conditionalSkills.set(Pe.name,Pe);
unconditional, ${we.length} conditional, managed: ${C.length}, user: ${P.length}, project: ${D.flat().length}, additional: ${F.flat().length}, legacy commands
getPluginSkills: Processing
'''
observed = "2026-11-15"
expires = "2026-12-15"

[[stem]]
provenance = "document"
title = "Extend Claude with skills"
revision = "as served on 2026-11-15"
locator = "Frontmatter reference, paths"
quote = "When set, Claude loads the skill automatically only when working with files matching the patterns."
observed = "2026-11-15"
url = "https://code.claude.com/docs/en/skills"
+++

Claude Code 2.1.269 holds back a skill whose frontmatter sets paths, until a matching
file is touched, only when the skill comes from a skills directory: managed, user,
project, or an added directory. Plugin skills are loaded by a separate function,
getPluginSkills, that does not apply the split, so paths does not hold them back. The
skills in agent/ set no paths, so that each is listed the same way when installed as
a plugin and when copied into a skills directory.

Medium: read from the code bundled in the installed binary, and not run in a session.
The documentation says that paths limits when a skill loads, and does not say whether
plugin skills differ.
