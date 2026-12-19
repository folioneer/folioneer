use folioneer_lib::core::{create_specta_builder, export_bindings};

fn main() {
    export_bindings(&create_specta_builder(), "../src/bindings.ts")
        .expect("Failed to export typescript bindings");

    println!("Bindings generated successfully!");
}
