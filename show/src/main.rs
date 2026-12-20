use pilotav_lighting::Patch;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = std::env::args().nth(1).ok_or("Supply a patch JSON path")?;
    let patch: Patch = serde_json::from_reader(std::fs::File::open(file)?)?;
    patch.validate()?;
    println!(
        "Validated {} fixtures and {} groups",
        patch.fixtures.len(),
        patch.groups.len()
    );
    Ok(())
}
