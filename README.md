Pages: https://peachpearorange.github.io/driftlight/

# Driftlight

A sandbox space sim in Rust. Everything (factions, ships, planets) is grown from seeds.

**Play it in the browser:** https://peachpearorange.github.io/driftlight/ (press H in game for controls)

![Ships grown from faction genomes](docs/shots/ships.png)

```
./build_web.sh && python3 -m http.server -d web 8080   # then open http://localhost:8080
cargo run --release                                     # native window
cargo test --release
```

Design decisions are tagged in the code and collected in [DESIGN_DECISIONS.md](DESIGN_DECISIONS.md).
