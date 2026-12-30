fn main() {
    rune::run(rune::AppSpec::new(
        "Perto",
        (1024.0, 720.0),
        || (),
        |_, _| rune::text("Perto"),
    ));
}
