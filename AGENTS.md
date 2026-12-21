# PilotAV development

Read docs/requirements.md and check implementation against docs/roadmap.md.
Keep portable programming separate from local network, credentials and pairing.
Preserve versioned archive readers, native browser UI and Rust workspace boundaries.
Keep media external. Review licensing before changing Cargo.lock.

Use disposable data and cache directories, loopback and fake receivers only.
Never arm venue equipment, run multicast smoke tests on a shared network,
commit local data, deploy, or push without explicit authorization.
On Windows GNU dot-source tools/windows-gnu.ps1 with MinGW available.
Run the commands in .github/workflows/checks.yml for release verification.
Browser integration scripts require additional media and browser setup.
Document platform gaps and test ownership, pause and release on output changes.
