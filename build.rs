fn main() {
    use std::{env, fs, path::PathBuf};
    println!("cargo:rerun-if-env-changed=SIMAVR_SOURCE");
    println!("cargo:rerun-if-changed=native/avr.c");
    let source = PathBuf::from(env::var_os("SIMAVR_SOURCE")
        .expect("SIMAVR_SOURCE must point to a simavr v1.7 source checkout"));
    let simavr = source.join("simavr");
    let sim = simavr.join("sim");
    let cores = simavr.join("cores");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    assert!(cores.join("sim_mega328.c").is_file(), "invalid SIMAVR_SOURCE");
    println!("cargo:rerun-if-changed={}", sim.display());
    println!("cargo:rerun-if-changed={}", cores.display());
    fs::write(out.join("sim_core_config.h"),
        "#ifndef __SIM_CORE_CONFIG_H__\n#define __SIM_CORE_CONFIG_H__\n#define CONFIG_SIMAVR_VERSION \"1.7\"\n#define CONFIG_MEGA328 1\n#define CONFIG_MEGA168 1\n#define CONFIG_MEGA1280 1\n#define CONFIG_MEGA2560 1\n#define CONFIG_TINY85 1\n#endif\n").unwrap();
    fs::write(out.join("sim_core_decl.h"),
        "#include \"sim_core_config.h\"\nextern avr_kind_t mega328, mega168, mega1280, mega2560, tiny85;\nextern avr_kind_t *avr_kind[];\n#ifdef AVR_KIND_DECL\navr_kind_t *avr_kind[] = { &mega328, &mega168, &mega1280, &mega2560, &tiny85, NULL };\n#endif\n").unwrap();
    for (name, source) in [("mega328.c", "sim_mega328.c"), ("megax8.c", "sim_megax8.c"), ("mega168.c","sim_mega168.c"), ("mega1280.c","sim_mega1280.c"), ("mega2560.c","sim_mega2560.c"), ("tiny85.c","sim_tiny85.c"), ("tinyx5.c","sim_tinyx5.c")] {
        fs::write(out.join(name), format!("#define AVR_CORE 1\n#include \"{source}\"\n")).unwrap();
    }

    // TWINT is sticky when the ISR is dispatched, but writing one must clear it.
    let mut twi = fs::read(sim.join("avr_twi.c")).unwrap();
    let original = b"avr_clear_interrupt_if(avr, &p->twi, twint);";
    let corrected = b"avr_clear_interrupt_if(avr, &p->twi, twint);\n\tif (cleared)\n\t\tavr_regbit_clear(avr, p->twi.raised);";
    let matches: Vec<_> = twi.windows(original.len()).enumerate()
        .filter_map(|(offset, bytes)| (bytes == original).then_some(offset)).collect();
    assert_eq!(matches.len(), 1, "unexpected simavr TWI source");
    let offset = matches[0];
    twi.splice(offset..offset + original.len(), corrected.iter().copied());
    fs::write(out.join("avr_twi.c"), twi).unwrap();

    let mut build = cc::Build::new();
    build.include(&sim).include(&simavr).include(&cores).include(&out)
        .flag_if_supported("-std=gnu11")
        .warnings(false)
        .file("native/avr.c").file(out.join("avr_twi.c"));
    for core in ["mega328","megax8","mega168","mega1280","mega2560","tiny85","tinyx5"] {build.file(out.join(format!("{core}.c")));}
    for file in [
        "avr_acomp", "avr_adc", "avr_bitbang", "avr_eeprom", "avr_extint",
        "avr_flash", "avr_ioport", "avr_spi", "avr_timer",
        "avr_uart", "avr_watchdog", "sim_avr", "sim_cmds", "sim_core",
        "sim_cycle_timers", "sim_gdb", "sim_hex", "sim_interrupts", "sim_io",
        "sim_irq", "sim_utils", "sim_vcd_file",
    ] {
        build.file(sim.join(format!("{file}.c")));
    }
    build.compile("pinarium_avr");
    println!("cargo:rustc-link-lib=m");
    if matches!(env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("linux" | "android")) {
        println!("cargo:rustc-link-arg-cdylib=-Wl,--no-undefined");
    }
}
