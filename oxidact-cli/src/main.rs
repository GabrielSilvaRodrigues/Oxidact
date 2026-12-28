use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

fn main() {
    let args: Vec<String> = env::args().collect();

    if let Err(err) = run(&args) {
        eprintln!("Erro: {}", err);
        std::process::exit(1);
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(command) = args.get(1).map(String::as_str) else {
        print_help();
        return Ok(());
    };

    match command {
        "doctor" => doctor(),
        "new" => handle_new(args),
        "build" => {
            let target = args
                .get(2)
                .ok_or_else(|| "Uso: oxidact build <desktop|web|android|ios>".to_string())?;
            build_target(target)
        }
        "web" => run_web(),
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        _ => Err(format!("Comando desconhecido: {command}")),
    }
}

fn doctor() -> Result<(), String> {
    check_command("cargo", "Rust/Cargo");
    check_command("rustc", "Rust compiler");
    check_command("wasm-pack", "Web builds");
    check_command("cargo-apk", "Android APK builds");
    if cfg!(target_os = "macos") {
        check_command("xcrun", "iOS builds");
    }
    Ok(())
}

fn handle_new(args: &[String]) -> Result<(), String> {
    if args.len() < 4 {
        return Err("Uso: oxidact new screen <Nome>".into());
    }

    let sub = args[2].as_str();

    match sub {
        "screen" => {
            let name = &args[3];
            create_screen(name)
        }
        _ => Err("Subcomando desconhecido".into()),
    }
}

fn build_target(target: &str) -> Result<(), String> {
    match target {
        "desktop" => run_command("cargo", &["build", "--package", "oxidact_app", "--release"]),
        "web" => run_command(
            "wasm-pack",
            &["build", "--release", "--target", "web", "--out-dir", "pkg"],
        ),
        "android" => {
            check_tool("cargo-apk", "gerar APK")?;
            run_command("rustup", &["target", "add", "aarch64-linux-android"])?;
            run_command(
                "cargo",
                &["apk", "build", "--package", "oxidact_app", "--release"],
            )
        }
        "ios" => build_ios(),
        _ => Err(format!(
            "Alvo desconhecido: {target}. Use desktop, web, android ou ios."
        )),
    }
}

fn build_ios() -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("O build iOS requer macOS com Xcode instalado.".into());
    }
    check_tool("xcrun", "Xcode")?;
    run_command("rustup", &["target", "add", "aarch64-apple-ios"])?;
    run_command(
        "cargo",
        &[
            "build",
            "--package",
            "oxidact_app",
            "--lib",
            "--release",
            "--target",
            "aarch64-apple-ios",
        ],
    )?;
    println!(
        "Biblioteca iOS gerada em target/aarch64-apple-ios/release/liboxidact_app.a; \
         vincule-a a um app Xcode para gerar um IPA."
    );
    Ok(())
}

fn run_web() -> Result<(), String> {
    build_target("web")?;
    run_command("python3", &["-m", "http.server", "8080"])
}

fn create_screen(name: &str) -> Result<(), String> {
    let variant = name.trim();

    if variant.is_empty() {
        return Err("Nome da screen nao pode ser vazio".into());
    }

    insert_in_enum("src/navigation/mod.rs", "Screen", variant)?;

    println!("[ok] Screen '{}' criada com sucesso!", variant);

    Ok(())
}

fn insert_in_enum(file_path: &str, enum_name: &str, new_variant: &str) -> Result<(), String> {
    let path = Path::new(file_path);

    let content = fs::read_to_string(path).map_err(|e| format!("Erro ao ler arquivo: {}", e))?;

    let enum_start = content
        .find(&format!("enum {}", enum_name))
        .ok_or_else(|| format!("Enum '{}' nao encontrada", enum_name))?;

    let enum_body = &content[enum_start..];

    // 🔥 CORREÇÃO: robusto
    let close_rel = enum_body
        .rfind('}')
        .ok_or_else(|| "Nao foi possivel localizar fim da enum".to_string())?;

    let insert_pos = enum_start + close_rel;

    if content.contains(new_variant) {
        return Err("Variant ja existe na enum".into());
    }

    let new_content = format!(
        "{}    {},\n{}",
        &content[..insert_pos],
        new_variant,
        &content[insert_pos..]
    );

    fs::write(path, new_content).map_err(|e| format!("Erro ao escrever arquivo: {}", e))?;

    Ok(())
}

fn check_command(cmd: &str, purpose: &str) {
    match check_tool(cmd, purpose) {
        Ok(()) => println!("[ok] {cmd} ({purpose})"),
        Err(_) => println!("[ausente] {cmd} ({purpose})"),
    }
}

fn check_tool(cmd: &str, purpose: &str) -> Result<(), String> {
    match Command::new(cmd).arg("--version").output() {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err(format!("{cmd} não encontrado; necessário para {purpose}."))
        }
        Err(error) => Err(format!("Falha ao verificar {cmd}: {error}")),
    }
}

fn run_command(program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program).args(args).status().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!("{program} não encontrado. Instale a ferramenta exigida para este alvo.")
        } else {
            format!("Falha ao iniciar {program}: {error}")
        }
    })?;

    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{program} terminou com status {}.",
            status
                .code()
                .map_or_else(|| "desconhecido".to_string(), |code| code.to_string())
        ))
    }
}

fn print_help() {
    println!("Oxidact CLI");
    println!();
    println!("Comandos:");
    println!("  doctor                       Verifica ferramentas instaladas");
    println!("  new screen <Nome>            Cria uma nova screen");
    println!("  build <desktop|web|android|ios> Compila para um alvo");
    println!("  web                          Compila e serve a versao Web em :8080");
    println!();
    println!("  Android requer cargo-apk e Android SDK/NDK.");
    println!("  iOS compila a biblioteca Rust (macOS/Xcode); IPA exige um app Xcode.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_build_targets() {
        assert!(build_target("windows")
            .unwrap_err()
            .contains("Alvo desconhecido"));
    }

    #[test]
    fn ios_build_is_rejected_off_macos() {
        if !cfg!(target_os = "macos") {
            assert!(build_target("ios").unwrap_err().contains("macOS"));
        }
    }
}
