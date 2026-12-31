//! Prints everything in a library as JSON: `cargo run --example dump -- <templates folder> <user folder>`

use std::{env, error::Error};

use takeworks_library::Library;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let [built_in, user] = args.as_slice() else { return Err("usage: dump <templates folder> <user folder>".into()) };
    let library = Library::new(built_in, user);
    let everything = serde_json::json!({
        "projects": library.projects()?,
        "templates": library.templates()?,
        "music": library.tracks()?,
        "footage": library.footage()?,
        "style": library.shared_style()?,
    });
    println!("{everything}");
    Ok(())
}
