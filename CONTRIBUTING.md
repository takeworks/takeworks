# Contributing

Run these before you open a pull request. CI runs the same three.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Code

- File names, identifiers, comments, logs and errors are in English. Text people see in the app goes through the UI's translation files.
- One module, one job. Its first line says what the job is.
- Comments explain why. Names explain what.
- Give a number a name when its meaning is not obvious, and say where it came from.
- Libraries return a typed error. They do not print, exit or panic on bad input.
- No `unsafe`.

## License

Contributions are covered by the [Contributor License Agreement](CLA.md). You keep your copyright.

Do not paste code from other projects unless its license allows it here and you name the source in the pull request.

## Changes

- A bug fix comes with a test that fails without it.
- Keep a pull request to one change. Move code and change behavior in separate pull requests.
- Never commit keys, `.env` files, or audio, video and images you do not have the right to share.
