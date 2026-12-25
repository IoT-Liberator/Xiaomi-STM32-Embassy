//! One vector table per family.
const LINES: usize = 97;
type Entry = unsafe extern "C" fn();
#[repr(C, align(512))]
struct Vectors([Entry; 16 + LINES]);
unsafe extern "C" {
    fn HardFault();
    fn DefaultHandler();
}
/// TIM5 has the same line in both families.
const TIM5: usize = 50;
const fn table(own: &[(usize, extern "C" fn())]) -> Vectors {
    let mut t: [Entry; 16 + LINES] = [DefaultHandler; 16 + LINES];
    t[3] = HardFault;
    t[16 + TIM5] = crate::time::on_interrupt_c;
    let mut n = 0;
    while n < own.len() {
        t[16 + own[n].0] = own[n].1;
        n += 1;
    }
    Vectors(t)
}
static GD: Vectors = table(ports_gd::HANDLERS);
static ST: Vectors = table(ports_st::HANDLERS);

pub(crate) fn select(st: bool) {
    let table = if st { &ST } else { &GD };
    // SAFETY: interrupts are masked, the table is complete and aligned.
    unsafe { (*cortex_m::peripheral::SCB::PTR).vtor.write(core::ptr::from_ref(table) as u32) };
    cortex_m::asm::dsb();
    cortex_m::asm::isb();
}
