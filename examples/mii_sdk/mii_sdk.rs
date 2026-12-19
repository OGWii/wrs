//! Move a synthetic Mii between a plaza and a Wii Remote image in memory.
//! This example does not access the console database or a controller.
#![cfg_attr(target_arch = "powerpc", no_std)]
#![cfg_attr(target_arch = "powerpc", no_main)]

use ogc_mii::{MII_REMOTE_BLOCK, Mii, MiiDb, MiiError, MiiRemote, MiiResult, mii_id_make};

fn example() -> MiiResult<()> {
    let mut person = Mii::default_female();
    person.id = mii_id_make(0, &[0x02, 0, 0, 0, 0, 1]);
    person.set_name("Example");
    person.check()?;

    let mut plaza = MiiDb::new_empty_for_test();
    let slot = plaza.add(&person)?;
    let plaza = MiiDb::attach(plaza.into_bytes())?;
    let stored = plaza.get(slot)?.to_store();
    let imported = Mii::from_bytes(&stored)?;
    if imported.to_raw() != person.to_raw() {
        return Err(MiiError::Format);
    }

    let mut remote = MiiRemote::default();
    let index = remote.free_slot()?;
    remote.put(index, &imported)?;
    let mut image = [0; 2 * MII_REMOTE_BLOCK];
    let block = remote.build();
    for copy in image.as_chunks_mut::<MII_REMOTE_BLOCK>().0 {
        copy.copy_from_slice(&block);
    }

    // Damage the first checksum. The reader must recover the second copy.
    image[MII_REMOTE_BLOCK - 1] ^= 1;
    let recovered = MiiRemote::parse(&image)?;
    if recovered.copy != 1 {
        return Err(MiiError::Format);
    }
    let restored = recovered.get(index)?;
    if restored.to_raw() != person.to_raw() || restored.name_string() != "Example" {
        return Err(MiiError::Format);
    }
    Ok(())
}

#[cfg(not(target_arch = "powerpc"))]
fn main() -> MiiResult<()> {
    example()?;
    println!("PASS Mii SDK: Example returned from the synthetic Wii Remote image");
    Ok(())
}

#[cfg(target_arch = "powerpc")]
mod wii {
    use ogc_system_probe::alloc_support::{ALLOCATOR, BumpAllocator};

    #[used]
    static ALLOCATOR_LINK: &BumpAllocator = &ALLOCATOR;

    #[unsafe(no_mangle)]
    pub extern "C" fn main(_argc: i32, _argv: *mut *mut u8) -> i32 {
        ogc_system::init();
        match super::example() {
            Ok(()) => {
                ogc_system::report(format_args!("PASS Mii SDK: synthetic plaza and remote\n"));
                0
            }
            Err(error) => {
                ogc_system::report(format_args!("FAIL Mii SDK: {error}\n"));
                error.code()
            }
        }
    }

    #[panic_handler]
    fn panic(_info: &core::panic::PanicInfo<'_>) -> ! {
        loop {
            core::hint::spin_loop();
        }
    }
}
