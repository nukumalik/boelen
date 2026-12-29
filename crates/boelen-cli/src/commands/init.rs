use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use boelen_manifest::{BoelenConfig, ProjectMeta, SurfaceConfig};
use boelen_pkg::validate_safe_filename;

const STARTER_MAIN: &str = r#"TAX_RATE = 0.11

def calc_total(price: float, qty: int, discount_pct: float) -> float:
    subtotal = price * qty
    discount = subtotal * (discount_pct / 100.0)
    return (subtotal - discount) * (1.0 + TAX_RATE)

print(f"Total: {calc_total(100.0, 2, 10.0)}")
"#;

pub fn run(name: &str) -> Result<()> {
    let root = Path::new(name);
    let project_name = root
        .file_name()
        .and_then(|n| n.to_str())
        .context("invalid project directory name")?;
    validate_safe_filename(project_name)
        .with_context(|| format!("invalid project name `{project_name}`"))?;
    if root.exists() {
        bail!("directory `{name}` already exists");
    }

    fs::create_dir_all(root.join("app")).context("create app directory")?;

    let config = BoelenConfig {
        project: ProjectMeta {
            name: root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(name)
                .to_string(),
            version: "0.1.0".to_string(),
            entry: Some("app/main.py".to_string()),
            description: Some("Boelen v0.1 CLI project".to_string()),
        },
        surface: Some(SurfaceConfig {
            kind: "cli-surface".to_string(),
            host: None,
            port: None,
        }),
        build: None,
        dependencies: Default::default(),
    };

    fs::write(root.join("boelen.toml"), config.to_toml()?).context("write boelen.toml")?;
    fs::write(root.join("app/main.py"), STARTER_MAIN).context("write app/main.py")?;
    fs::write(root.join(".gitignore"), "/.boelen/\n/dist/\n").context("write .gitignore")?;

    println!("Initialized Boelen project `{name}`.");
    println!("Next steps:\n  cd {name}\n  boelen build --release");
    Ok(())
}
