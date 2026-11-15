<!-- epistem:begin -->
## Project knowledge

The code in this repository and the systems it talks to are the source of truth. If a
record or instruction disagrees with what you observe there, follow what you observe,
correct the record, and say so in your final message.

Records are in `epistem/`, one file per topic. Read a record before changing or relying
on what it covers.

- `epistem/annex-auto-init.md`: when git-annex initializes a clone by itself, and what that writes
- `epistem/annex-auto-init-linux.md`: whether git-annex initializes a clone the same way on Linux
- `epistem/annex-auto-init-switches.md`: stopping git-annex from initializing a clone
- `epistem/annex-description-publication.md`: which pushes publish a clone's git-annex description

Record what you learn while working on a task so that later agents do not have to
rediscover it. Add a record only for a finding that took effort to establish, is not
evident from the code, and is likely to be needed again. `epistem new` creates one.
Evidence is added with `epistem stem add` and rechecked with `epistem stem refresh`,
which quote a file's lines and take a command's output on standard input, so that what
is recorded is what was printed.
<!-- epistem:end -->
