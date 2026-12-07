+++
id = "annex-c-locale"
topic = "git-annex and file names that are not ASCII under a non-UTF-8 locale"
confidence = "high"
assessed = "2026-12-07"
judged = "3edc8a62f1f26544"
recheck = "Pipe the `run` line of each `command` stem, run from the repository root, to `epistem stem refresh annex-c-locale <n>`. The first needs Docker, the second Linux with git-annex. The claim holds while the cases without `C.UTF-8` print no JSON line and `exit 0` for the accented name."

[[stem]]
provenance = "source"
path = "src/annex.rs"
quote = '''
fn child_environment(os: &str) -> &'static [(&'static str, &'static str)] {
    if os == "linux" {
        &[("LC_ALL", "C.UTF-8")]
    } else {
        &[]
    }
}
'''

[[stem]]
provenance = "command"
run = "docker run --rm -v \"$PWD/scripts:/scripts:ro\" debian:testing-slim sh -c 'apt-get -qq update && apt-get -qq install -y --no-install-recommends git git-annex > /dev/null 2>&1 && /scripts/measure-annex-locale.sh'"
output = '''
git-annex 10.20261026, Linux
glibc 2.43
locale -a: 3 names, C and POSIX among them:
C
C.utf8
POSIX
$ git annex add --json naïve.png
exit 0
annexed: no
$ LC_ALL=C git annex add --json naïve.png
exit 0
annexed: no
$ LC_ALL=C.UTF-8 git annex add --json naïve.png
{"command":"add","error-messages":[],"file":"naïve.png","input":["naïve.png"],"key":"SHA256E-s12--f61008aded15c59370287b10ea738b3aca62734aa44f57efdb0c391a93efd44c.png","success":true}
exit 0
annexed: yes
$ LC_ALL=xx_XX.UTF-8 git annex add --json naïve.png
exit 0
annexed: no
$ LC_ALL=C git annex add --json plain.png
{"command":"add","error-messages":[],"file":"plain.png","input":["plain.png"],"key":"SHA256E-s12--f61008aded15c59370287b10ea738b3aca62734aa44f57efdb0c391a93efd44c.png","success":true}
exit 0
annexed: yes
'''
observed = "2026-11-14"
expires = "2026-12-14"

[[stem]]
provenance = "document"
title = "GNU C Library NEWS"
revision = "tag glibc-2.35 of sourceware.org/git/glibc.git"
locator = "Version 2.35, Major new features"
quote = "Support for the C.UTF-8 locale has been added to glibc. [...] The locale is not built into glibc, and must be installed."
observed = "2026-11-14"

[[stem]]
provenance = "command"
run = "cargo test --test cli an_artifact_with_a_name_that_is_not_ascii 2>&1 | grep '^test an_'"
output = '''
test an_artifact_with_a_name_that_is_not_ascii_is_added_in_any_locale ... ok
'''
observed = "2026-11-14"
expires = "2026-12-14"

[[stem]]
provenance = "source"
path = "tests/cli/artifacts.rs"
quote = '''
#[cfg(target_os = "linux")]
#[test]
fn an_artifact_with_a_name_that_is_not_ascii_is_added_in_any_locale() {
    let repo = annexed_store_with_r();
    let source = repo.base().join("na\u{ef}ve.png");
    fs::write(&source, b"image bytes").unwrap();
    for locale in ["C", "POSIX", "en_US.UTF-8"] {
        let added = repo.epistem_with(
            &["artifact", "add", source.to_str().unwrap(), "--record", "r"],
            &[("LC_ALL", locale)],
'''
+++

On Linux, when the locale is not UTF-8 (`C`, none set, or a name that is not installed), `git annex add` prints nothing and adds nothing for a file whose name is not ASCII, and exits with 0. Under `C.UTF-8` it adds the file. epistem therefore gives every git-annex process on Linux `LC_ALL=C.UTF-8`, and `epistem artifact add` fails when git-annex reports no file and the file has no key.

High: `scripts/measure-annex-locale.sh` printed the first output above twice on 2026-11-14 in a `debian:testing-slim` container (x86_64, git 2.53.0), where `C.UTF-8` is present without the `locales` package. The setting needs that locale installed. Where it is missing git-annex behaves as under `C`, and `epistem artifact add` fails instead of adding the file. On macOS 15.8.1 the script added the file in all five cases (git-annex 10.20261113), so nothing is set there. The Linux-only test quoted above passed in such a container with Rust 1.100.0, and failed on a copy whose `child_environment` set nothing on Linux.
