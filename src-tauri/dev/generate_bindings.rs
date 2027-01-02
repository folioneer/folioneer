use folioneer_lib::core::{bindings_path, create_specta_builder, export_bindings};

fn main() {
    export_bindings(&create_specta_builder(), &bindings_path())
        .expect("Failed to export typescript bindings");

    println!("Bindings generated successfully!");
}
