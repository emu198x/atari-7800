//! Changing region from a script or an MCP session, with a BIOS of the wrong
//! size in the ROM folder.
//!
//! The folder comes from an environment variable, so the check runs in a second
//! copy of this test that is started with it set.

use std::process::Command;

use emu198x_runtime_atari_7800::{Atari7800Runtime, Atari7800SessionQueryProvider, Model};
use emu198x_shell::{HeadlessSession, MachineCore};

const ROM_DIR: &str = "EMU198X_A7800_ROM_DIR";
const SECOND_COPY: &str = "EMU198X_TEST_SECOND_COPY";
const NAME: &str = "a_console_without_a_bios_never_reads_the_rom_folder";

fn session(
    runtime: Atari7800Runtime,
) -> HeadlessSession<Atari7800Runtime, Atari7800SessionQueryProvider> {
    HeadlessSession::new_with_query_provider(
        runtime,
        Model::A7800Ntsc.frame_ticks(),
        Atari7800SessionQueryProvider,
    )
}

#[test]
fn a_console_without_a_bios_never_reads_the_rom_folder() {
    if std::env::var_os(SECOND_COPY).is_none() {
        let folder = std::env::temp_dir().join(format!("a7800-region-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("folder");
        for name in ["7800.u7", "c300558-001b.u7"] {
            std::fs::write(folder.join(name), [0; 100]).expect("short BIOS");
        }
        let status = Command::new(std::env::current_exe().expect("this test"))
            .args([NAME, "--exact"])
            .env(SECOND_COPY, "1")
            .env(ROM_DIR, &folder)
            .env_remove("EMU198X_A7800_BIOS")
            .env_remove("EMU198X_A7800_PAL_BIOS")
            .status()
            .expect("second copy");
        std::fs::remove_dir_all(&folder).expect("tidy up");
        assert!(status.success());
        return;
    }

    let mut runtime = Atari7800Runtime::blank_without_bios(Model::A7800Pal);
    runtime
        .insert_cartridge(vec![0x5A; 0x4000])
        .expect("cartridge");
    let mut bare = session(runtime);
    for model in [Model::A7800Ntsc, Model::A7800Pal] {
        let switched =
            Atari7800Runtime::set_machine(&mut bare, model.variant_id()).expect("region change");
        assert_eq!(switched.machine, model.variant_id());
        assert_eq!(switched.profile_id, model.profile_id());
        assert_eq!(switched.display_name, model.display_name());
        assert_eq!(bare.machine().model(), model);
        assert!(bare.machine().cartridge_loaded());
    }
    assert!(Atari7800Runtime::set_machine(&mut bare, "7801").is_err());

    // One that does look for its BIOS still says what is wrong with it.
    let blank = Atari7800Runtime::blank(Model::A7800Pal);
    let error = Atari7800Runtime::set_machine(&mut session(blank), Model::A7800Ntsc.variant_id())
        .expect_err("short BIOS");
    assert!(error.to_string().contains("7800.u7"), "{error}");
}
