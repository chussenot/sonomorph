//! A bus declared again is declared anew, in place: the instruments
//! already routed to it hear its new settings, nothing of the first
//! declaration survives, and redeclaring takes no new bus. This is how a
//! palette re-voices a library bus (e.g. a recorded cabinet in place of
//! the modelled one) without copying the library's instruments.
#![cfg(feature = "render-advanced")]

use sonomorph::advanced::render_score;

fn render(name: &str, body: &str) -> Vec<f32> {
    let dir = std::env::temp_dir().join(format!("sono-redeclare-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(format!("{name}.score"));
    std::fs::write(
        &f,
        format!("score 1\nlength 1\ntail 0\n{body}note 0 1 s 57 100\n"),
    )
    .unwrap();
    let r = render_score(f.to_str().unwrap(), Some(48_000)).unwrap();
    r.frames().to_vec()
}

const INST: &str = "inst s synth bus=b gain=-12 wave=saw attack=0.001 sustain=1 release=0.01\n";

#[test]
fn a_redeclared_bus_takes_the_new_settings_only() {
    let once = render("once", &format!("bus b gain=-6 amp=0.7 hpf=200\n{INST}"));
    let again = render(
        "again",
        &format!("bus b gain=3 cab=4x12 lpf=500\n{INST}bus b gain=-6 amp=0.7 hpf=200\n"),
    );
    assert_eq!(
        once, again,
        "the second declaration must replace the first entirely"
    );
    let other = render("other", &format!("bus b gain=3 cab=4x12 lpf=500\n{INST}"));
    assert_ne!(
        once, other,
        "the settings must matter, or the test proves nothing"
    );
}

#[test]
fn redeclaring_takes_no_new_bus() {
    let mut body = String::from("bus b gain=0\n");
    body.push_str(INST);
    for i in 0..200 {
        body.push_str(&format!("bus b gain=-{}\n", i % 7));
    }
    body.push_str("bus b gain=-6\n");
    let many = render("many", &body);
    let once = render("plain", &format!("bus b gain=-6\n{INST}"));
    assert_eq!(many, once);
}
