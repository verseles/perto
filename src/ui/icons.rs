//! Small stroke icons and the expanded illustrations from docs/Perto.html.
use rune::Icon;

pub static WATCH: Icon = Icon::svg("watch", include_str!("../../assets/watch.svg"));
pub static PHONE: Icon = Icon::svg("phone", include_str!("../../assets/phone.svg"));
pub static WAVES: Icon = Icon::svg("waves", include_str!("../../assets/waves.svg"));

macro_rules! line {
    ($name:ident,$path:literal) => {
        pub static $name: Icon = Icon::svg(stringify!($name), concat!(
            r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d=""#,
            $path, r#""/></svg>"#
        ));
    };
}
line!(
    RADIO,
    "M12 10a2 2 0 1 0 0 4 2 2 0 1 0 0-4 M7.7 7.7a6.1 6.1 0 0 0 0 8.6 M16.3 7.7a6.1 6.1 0 0 1 0 8.6 M4.8 4.8a10.2 10.2 0 0 0 0 14.4 M19.2 4.8a10.2 10.2 0 0 1 0 14.4"
);
line!(HOME, "M3 10l9-8 9 8v10q0 1-1 1h-5v-8H9v8H4q-1 0-1-1Z");
line!(
    SETTINGS,
    "M3 7h3m5 0h10M3 17h10m5 0h3M6 7a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0M13 17a2.5 2.5 0 1 0 5 0 2.5 2.5 0 1 0-5 0"
);
line!(
    TEST,
    "M9 3h6M10 3v7L3.8 19.2Q3 21 5 21h14q2 0 1.2-1.8L14 10V3M8 14h8"
);
line!(PLAY, "M6 4Q6 2.5 7.5 3.5L20 12 7.5 20.5Q6 21.5 6 20Z");
line!(
    LOCK,
    "M5 10h14q1 0 1 1v9q0 1-1 1H5q-1 0-1-1v-9q0-1 1-1ZM7 10V7a5 5 0 0 1 10 0v3M12 14v3"
);
line!(
    KEY,
    "M14 3a6 6 0 1 1-1 11l-3 3H7v3H3v-4l7-7a6 6 0 0 1 4-6M16 7h.5"
);
line!(NEXT, "M9 5l7 7-7 7");
line!(TICK, "M4 12l5 5L20 6");
line!(
    WATCH_OUTLINE,
    "M7 6l1-4h8l1 4M7 18l1 4h8l1-4M5 9Q5 5 9 5h6q4 0 4 4v6q0 4-4 4H9q-4 0-4-4ZM12 9v3l2 1"
);
line!(
    PHONE_OUTLINE,
    "M7 2h10q2 0 2 2v16q0 2-2 2H7q-2 0-2-2V4q0-2 2-2ZM11 18h2"
);
line!(BLUETOOTH, "M5 6l13 12-6 4V2l6 4L5 18");
line!(SIGNAL, "M4 19v-3M9 19v-7M14 19V8M19 19V4");
line!(
    INFO,
    "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20M12 11v5M12 7.5v.1"
);
line!(TIME, "M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20M12 6v6l4 2");
line!(OUT, "M4 12h16m-7-7 7 7-7 7");
line!(IN, "M20 12H4m7-7-7 7 7 7");
line!(
    OFF,
    "M2 2l20 20M12 6V2l6 4-3.5 3.5M8.5 14.5 5 18M12 15v7l5-4"
);
line!(MOON, "M20 15A9 9 0 0 1 9 3a9.5 9.5 0 1 0 11 12Z");
line!(RESTART, "M3 4v6h6M3.5 10a9 9 0 1 1 1.8 8");
line!(SCREEN, "M4 4h16v13H4ZM2 20h20");
line!(PLUS, "M5 12h14M12 5v14");
line!(MINUS, "M5 12h14");
line!(OPTIONS, "M5 8h14M5 16h14M9 5v6M15 13v6");
