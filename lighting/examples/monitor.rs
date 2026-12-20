//! Offline patch and byte monitor. No network access.
use pilotav_lighting::{Fixture, Look, Patch, Result, level};
fn main() -> Result<()> {
    let mut patch = Patch::default();
    patch.add(
        1,
        128,
        Fixture {
            model: String::new(),
            label: String::new(),
            address: 1,
            universe: 1,
            profile: "IRGB".into(),
        },
    )?;
    let mut look = Look::new();
    for (id, f) in &patch.fixtures {
        look.insert(*id, f.home()?);
    }
    for line in std::io::stdin().lines().map_while(std::result::Result::ok) {
        let lower = line.to_lowercase();
        let (sel, value) = lower.split_once(" at ").ok_or("Use 1 Thru 8 At 75")?;
        for id in patch.select(sel, &[])? {
            look.get_mut(&id)
                .unwrap()
                .insert("intensity".into(), level(value)?);
        }
        println!("{:?}", patch.render(&look));
    }
    Ok(())
}
