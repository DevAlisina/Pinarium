use pinarium::{Circuit,Session,RunState};
use std::{fs,io::{self,Write}};
fn main()->Result<(),Box<dyn std::error::Error>>{
    let args:Vec<_>=std::env::args().collect();
    if args.len()<5 {
        return Err("usage: pinarium CIRCUIT.json ROM.elf|- STEPS OFFSET:IMAGE [OFFSET:IMAGE ...]".into());
    }
    let mut session=Session::new(Circuit::from_json(&fs::read_to_string(&args[1])?)?)?;
    if session.chip().rom_required() {session.load_rom(&fs::read(&args[2])?)?;}
    else if args[2] != "-" {return Err("AVR targets use - in place of ROM.elf".into());}
    let steps:u64=args[3].parse()?;
    for item in &args[4..] {
        let (offset,path)=item.split_once(':').ok_or("expected OFFSET:IMAGE")?;
        let offset=if let Some(hex)=offset.strip_prefix("0x"){usize::from_str_radix(hex,16)?}else{offset.parse()?};
        session.write_flash(offset,&fs::read(path)?)?;
    }
    session.boot()?;
    let mut remaining=steps;
    while remaining>0 {
        let n=remaining.min(100_000);
        let result=session.run(n)?;
        io::stdout().write_all(&session.take_uart())?;
        remaining-=n;
        if result!=RunState::BudgetReached {return Err(format!("emulator stopped: {result:?}").into());}
    }
    eprintln!("{}",session.snapshot());
    Ok(())
}
