use super::*;

const LONG: Duration = Duration::from_secs(30);
const SHORT: Duration = Duration::from_millis(20);

#[test]
fn nothing_is_cut_off_before_it_is_set() {
    assert_eq!(Cutoff::default().remaining(), Duration::MAX);
}

#[test]
fn a_set_cutoff_counts_down_to_zero() {
    let cutoff = Cutoff::default();
    cutoff.set(Instant::now() + LONG);
    let left = cutoff.remaining();
    assert!(left <= LONG && left > SHORT, "left {left:?}");
    cutoff.set(Instant::now());
    assert_eq!(cutoff.remaining(), Duration::ZERO);
}

#[test]
fn a_pause_lasts_as_long_as_it_was_asked_to() {
    let started = Instant::now();
    Cutoff::default().pause(SHORT);
    assert!(started.elapsed() >= SHORT);
}

#[test]
fn setting_the_cutoff_wakes_a_pause() {
    let cutoff = Cutoff::default();
    let started = Instant::now();
    std::thread::scope(|threads| {
        let sleeper = threads.spawn(|| cutoff.pause(LONG));
        std::thread::sleep(SHORT);
        cutoff.set(Instant::now());
        sleeper.join().expect("the pause ends");
    });
    assert!(started.elapsed() < LONG);
}
