use std::{env, fs, path::Path};

fn main() {
    if let Err(error) = run() {
        eprintln!("Erro Oxidact: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 || args[1] != "build" || args.len() > 4 {
        return Err("Uso: cargo run -p oxd-cli -- build <arquivo.oml> [tema.oss]".to_string());
    }

    let oml_path = Path::new(&args[2]);
    let oml_source = fs::read_to_string(oml_path)
        .map_err(|error| format!("Erro ao ler {}: {error}", oml_path.display()))?;
    let oml = oxd_parser::parse_oml(&oml_source)?;
    let theme = args
        .get(3)
        .map(|path| {
            fs::read_to_string(path)
                .map(|source| oxd_parser::parse_oss(&source))
                .map_err(|error| format!("Erro ao ler {path}: {error}"))
        })
        .transpose()?;
    let generated = oxd_codegen::generate_rust(&oml, theme.as_ref())?;
    print!("{generated}");
    Ok(())
}
