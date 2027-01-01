use winapril::downloads::{native, root};
fn main() {
    if let (Some(origin), Ok(dir)) = (std::env::args().nth(1), root()) {
        let _ = native::serve(
            &origin,
            &dir,
            std::io::stdin().lock(),
            std::io::stdout().lock(),
        );
    }
}
