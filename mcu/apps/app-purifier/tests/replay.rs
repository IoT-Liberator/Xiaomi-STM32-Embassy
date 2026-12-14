//! Synthetic frames and operating points exercise the production control path.
use app_purifier::{Appliance, DEFAULTS, motor, product};
use drv_pms::{Kind, Reading, encode};
use product_inputs::Model::{self, *};
use purifier_core::{Mode, Settings, fan::TimerCodec, profile::Rpm};
fn unit(model: Model, mode: Mode, favorite_level: u8, fan_level: u8) -> Appliance {
    let mut a = Appliance::new(model, Default::default(), 0);
    a.restore(Some(Settings {
        power: true,
        mode,
        favorite_level,
        fan_level,
        ..DEFAULTS
    }));
    a
}
fn frame(a: &mut Appliance, now: u64, pm: u16, index: u16, flag: u16) {
    let mut fields = [0; 13];
    fields[1] = pm;
    fields[2] = 80;
    fields[3] = index;
    fields[12] = flag;
    for b in encode(Reading::from_words(Kind::H44, fields)) {
        a.particle_byte(now, b);
    }
}
#[test]
fn elite_layout_flag_changes_air_band_then_demand() {
    let mut a = unit(Meb1, Mode::Auto, 0, 1);
    frame(&mut a, 0, 20, 8, 0);
    let first = a.step(0, 0, 0);
    assert_eq!(first.snapshot.pm25, Some(20));
    assert_eq!(first.speed.map(Rpm::get), Some(470));
    assert_eq!(
        (a.link.product.coarse, a.link.product.band),
        (Some(8), Some(0))
    );
    frame(&mut a, 1, 20, 8, 1);
    assert_eq!(a.step(1, 0, 0).speed.map(Rpm::get), Some(470));
    assert_eq!(
        (a.link.product.coarse, a.link.product.band),
        (Some(39), Some(4))
    );
    for i in 1..=5 {
        a.step(i * 1000, 0, i as u32 * 45);
    }
    frame(&mut a, 5002, 20, 8, 1);
    assert_eq!(a.step(5002, 0, 225).speed.map(Rpm::get), Some(1400));
}
#[test]
fn elite_all_25_motor_commands() {
    let vectors = [
        470, 900, 1150, 1250, 1400, 1700, 470, 470, 600, 700, 800, 900, 1000, 1100, 1200, 1300,
        1400, 1500, 1550, 1600, 1650, 1700, 900, 1150, 1400,
    ];
    for (i, want) in vectors.into_iter().enumerate() {
        let mut a = match i {
            0..=5 => unit(Meb1, Mode::Auto, 0, 1),
            6 => unit(Meb1, Mode::Sleep, 0, 1),
            7..=21 => unit(Meb1, Mode::Favorite, (i - 7) as u8, 1),
            _ => unit(Meb1, Mode::Manual, 0, (i - 21) as u8),
        };
        if i < 6 {
            frame(&mut a, 0, [10, 21, 36, 56, 101, 151][i], 1, 0);
        }
        let speed = a.step(0, 0, 0).speed.unwrap();
        assert_eq!(speed.get(), want);
        let divider = motor(Meb1).codec.divider(speed).unwrap();
        let period = 4_000_000 / u32::from(want);
        assert_eq!(
            (divider.psc, divider.arr, divider.ccr),
            (71, period - 1, period / 2)
        );
    }
}
#[test]
fn fourth_generation_startup_and_maximum_without_tag() {
    for m in [Mb5, Vb4] {
        let mut a = unit(m, Mode::Favorite, 11, 1);
        assert_eq!(
            a.step(0, 0, 0).speed.map(Rpm::get),
            Some(product(m).speeds.sleep_rpm)
        );
        assert_eq!(a.step(500, 0, 100).speed.map(Rpm::get), Some(600));
        a.tag_present(true);
        let run = a.step(1000, 0, 225);
        assert_eq!(run.speed.unwrap().get(), if m == Mb5 { 2000 } else { 1650 });
        assert_eq!(run.snapshot.motor.unwrap().rpm, 900);
        assert!(a.step(1005, 1, 225).speed.is_none());
        assert!(a.step(1010, 0, 225).speed.is_none());
        assert!(a.step(1510, 0, 225).speed.is_some());
        let lid = a.step(1515, 2, 225);
        assert!(lid.speed.is_none());
        assert!(!lid.snapshot.door_open);
        assert!(a.link.product.grille_open);
        let both = a.step(1520, 3, 225);
        assert!(both.speed.is_none());
        assert!(both.snapshot.door_open && a.link.product.grille_open);
    }
}
#[test]
fn every_pair_of_pro_bands_uses_the_worse_reading() {
    for (i, pm) in [10, 21, 36, 56, 101, 151].into_iter().enumerate() {
        for (j, index) in [4, 9, 17, 25, 33, 42].into_iter().enumerate() {
            let mut a = unit(Vb4, Mode::Auto, 0, 1);
            frame(&mut a, 0, pm, index, 0);
            a.step(0, 0, 0);
            frame(&mut a, 501, pm, index, 0);
            let d = a.step(501, 0, 100);
            assert_eq!(a.link.product.band, Some(i.max(j) as u8));
            assert_eq!(
                d.speed.unwrap().get(),
                product(Vb4).speeds.auto_rpm[i.max(j)]
            );
        }
    }
}
#[test]
fn no_start_before_storage_and_no_zero_as_pwm() {
    for m in [Meb1, Mb5, Vb4, Za1] {
        let mut a = Appliance::new(m, Default::default(), 0);
        a.ctl.apply(purifier_core::Request::SetPower(true)).unwrap();
        assert!(a.step(0, 0, 0).speed.is_none());
        a.restore(Some(DEFAULTS));
        assert!(a.step(100, 0, 0).speed.is_none());
    }
}
