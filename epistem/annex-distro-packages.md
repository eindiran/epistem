+++
id = "annex-distro-packages"
topic = "which distributions package a git-annex older than the minimum"
confidence = "high"
assessed = "2026-12-21"
judged = "cc999fca82b9ab46"
recheck = "Run the `run` line of each `command` stem again and compare the versions with `MIN_VERSION` in `src/annex.rs`."

[[stem]]
provenance = "command"
run = "curl -sS 'https://people.canonical.com/~ubuntu-archive/madison.cgi?package=git-annex&text=on'"
output = '''
 git-annex | 5.20140412ubuntu1    | trusty/universe    | source, amd64, arm64, armhf, i386, powerpc, ppc64el
 git-annex | 5.20151208-1build1   | xenial/universe    | source, amd64, arm64, armhf, i386, powerpc, ppc64el, s390x
 git-annex | 6.20180227-1         | bionic/universe    | source, amd64, arm64, armhf, i386, ppc64el, s390x
 git-annex | 8.20200226-1         | focal/universe     | source, amd64, arm64, armhf, ppc64el, riscv64, s390x
 git-annex | 8.20210223-2ubuntu2  | jammy/universe     | source, amd64, arm64, armhf, ppc64el, riscv64, s390x
 git-annex | 10.20240129-1build1  | noble/universe     | source, amd64, arm64, ppc64el, riscv64, s390x
 git-annex | 10.20251029-1ubuntu1 | resolute/universe  | source, amd64, amd64v3, arm64, armhf, ppc64el, riscv64, s390x
 git-annex | 10.20251029-1ubuntu1 | stonking/universe  | source, amd64, amd64v3, arm64, armhf, ppc64el, riscv64, s390x
 git-annex | 10.20261026-1ubuntu1 | tenacious/universe | source, amd64, amd64v3, arm64, armhf, ppc64el, riscv64, s390x
'''
observed = "2026-12-21"
expires = "2027-01-20"

[[stem]]
provenance = "command"
run = "curl -sS 'https://api.ftp-master.debian.org/madison?package=git-annex&text=on'"
output = '''
git-annex  | 8.20210223-2          | oldoldstable              | source, amd64, arm64, armhf, i386
git-annex  | 10.20230126-3         | oldstable                 | source, amd64, arm64, i386, mips64el, mipsel, ppc64el, s390x
git-annex  | 10.20250416-2~bpo12+1 | oldstable-backports       | source, amd64, arm64, armel, armhf, i386, mips64el, mipsel, ppc64el, s390x
git-annex  | 10.20250416-2~bpo12+1 | oldstable-backports-debug | source
git-annex  | 10.20250416-2         | stable                    | source, amd64, arm64, armel, armhf, i386, ppc64el, riscv64, s390x
git-annex  | 10.20250416-2+deb13u1 | proposed-updates          | source, amd64, arm64, armel, armhf, i386, ppc64el, riscv64, s390x
git-annex  | 10.20250416-2+deb13u1 | proposed-updates-debug    | source
git-annex  | 10.20261026-1         | testing                   | source, amd64, arm64, armhf, i386, loong64, ppc64el, riscv64, s390x
git-annex  | 10.20261026-1         | unstable                  | source, amd64, arm64, armhf, i386, loong64, ppc64el, riscv64, s390x
git-annex  | 10.20261026-1         | unstable-debug            | source
'''
observed = "2026-12-21"
expires = "2027-01-20"

[[stem]]
provenance = "command"
run = "curl -sS https://changelogs.ubuntu.com/meta-release-development | grep -A2 -E '^Dist: (resolute|stonking|tenacious)'"
output = '''
Dist: resolute
Name: Resolute Raccoon
Version: 26.04.1 LTS
--
Dist: stonking
Name: Stonking Stingray
Version: 26.10
--
Dist: tenacious
Name: Tenacious T-Rex
Version: 27.04
'''
observed = "2026-12-21"
expires = "2027-01-20"

[[stem]]
provenance = "record"
id = "annex-min-version"
+++

On 2026-12-21 Ubuntu 26.04 (resolute) and 26.10 (stonking) packaged git-annex
10.20251029 and Debian stable packaged 10.20250416, all older than the minimum that
epistem accepts. Debian testing and unstable and Ubuntu 27.04 (tenacious) packaged
exactly the minimum, 10.20261026. The same versions were listed on 2026-11-14.

High: the archive listings of both distributions, fetched on the day recorded.
