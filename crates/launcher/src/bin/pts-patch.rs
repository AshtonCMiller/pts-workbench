//! Makes a delta patch when a release is built (scripts/release-files.js runs it): the new file compressed with the
//! old one as its reference (launcher::update::make_patch), checked by making the new file back from it.
//!
//! `pts-patch <old file> <new file> <patch to write>`

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [old, new, out] = args.as_slice() else {
        eprintln!("usage: pts-patch <old file> <new file> <patch to write>");
        return ExitCode::from(2);
    };
    let read = |p: &str| std::fs::read(p).map_err(|e| format!("couldn't read {p}: {e}"));
    let made = (|| -> Result<usize, String> {
        let (old, new) = (read(old)?, read(new)?);
        let patch = launcher::update::make_patch(&old, &new, 19).map_err(|e| format!("couldn't make the patch: {e}"))?;
        if launcher::update::apply_patch(&old, &patch, new.len() as u64).as_deref() != Some(new.as_slice()) {
            return Err("the patch doesn't make the new file back".into());
        }
        std::fs::write(out, &patch).map_err(|e| format!("couldn't write {out}: {e}"))?;
        Ok(patch.len())
    })();
    match made {
        Ok(n) => {
            println!("{n}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}