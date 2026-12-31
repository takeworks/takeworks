# sea-g2p 0.10.0

Turns Vietnamese text into the signs the Vietnamese voice reads. By Phạm Nguyễn Ngọc Bảo, Apache-2.0, see `LICENSE`.

`src` is the source of version 0.10.0 (<https://github.com/pnnbao97/sea-g2p>, commit `dae5ca83ea45f356c43bdb70a1bcd42e8729ff16`). It is
kept here because it is not on crates.io and its repository holds hundreds of megabytes of dictionaries, which every build would download.
`Cargo.toml` is ours: it leaves out the Python part.

One change: the three long word lists (`vi_bigrams.rs`, `vi_top_syllables.rs`, `top_words.rs`) are constants instead of arrays on the stack. The
compiler needed more than ten minutes for them, and the program ran out of stack.

To take a newer version, replace `src`, make the same change again, change the numbers above, and run `cargo test -p takeworks-voice`. The voice was taught with the signs of
this version, so listen to it before you keep a newer one.
