# file-organizer (beginner)

```bash
cargo run -q -p file-organizer --bin organize -- ~/Downloads            # dry run: prints the plan
cargo run -q -p file-organizer --bin organize -- ~/Downloads --apply
cargo run -q -p file-organizer --bin organize -- ~/Downloads --undo
```

Concepts: separating a pure plan from side effects (testable without a disk; the
existence check is passed in as a closure); `Path`/`PathBuf`/`OsStr` instead of `String`
for file names; `DirEntry::file_type` not following symlinks; collision handling;
a JSON journal for undo; `try_for_each` that still records partial progress.

Limitations (deliberate, documented in `apply`): the existence check and `rename` are not
atomic, so a file created concurrently at the destination could be replaced. `rename`
doesn't cross file systems, which is fine here because moves stay inside one directory.

Exercises: recurse into sub-directories with a depth limit; configurable categories from
a TOML file; group by modification month instead of type.
